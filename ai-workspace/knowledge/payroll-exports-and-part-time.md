# Part-time work, payment methods and payroll exports (WPS / Mudad / GOSI)

> **TO BE VERIFIED BY A SAUDI HR/LEGAL EXPERT BEFORE USE IN PRODUCTION.** Research reference, not legal advice.
> Confidence tags as in `saudi-labor-rules.md` §0 (HIGH / MEDIUM / LOW / UNVERIFIED). Quotes are at most 15 words.

| Field | Value |
|-------|-------|
| Card | T-0244 slices S8 + S9 (research part; rows 6 and 7 of the gap table); §13 = slice S5 (skipped months) |
| Author / area owner | claude-research |
| Researched | 2026-12-27 (official texts downloaded and read the same day unless the source table says otherwise). Second pass 2026-12-27: §7 aligned with PR #788, new §11 (q788-1), §12 (S9: GOSI file, Mudad acceptance). Third pass 2026-12-27: §13 (S5 skipped months, PR #799). Fourth pass: §14 (u822-21, `eos_applies`) |
| Reads with | `saudi-labor-rules.md` §8 (GOSI) and §9 (WPS), §14 rows 7a–7c; `gov-integrations.md` §2, §3, §8 |
| Code read | main `8070a335`: `backend/crates/payroll/src/wps.rs`, `gosi.rs`, `payments.rs`, `payslips.rs`; `backend/migrations/0008`, `0015`, `0020`, `0056`. Second pass: PR #788 head `39a81ea0` (branch `task/T-0244-s8-wps`): `migrations/0100_payroll_people_fields.sql`, `payroll/src/mudad.rs`, `wps.rs`, `summary.rs`, `people/src/payroll_details.rs`, `contracts.rs` |

## الخلاصة بالعربي

- **العمل لبعض الوقت** معرّف في المادة 2 من نظام العمل: ساعات أقل من **نصف** ساعات العمل اليومية المعتادة في المنشأة. واللائحة (م 27) تشترط عقدًا **مكتوبًا ومحدد المدة**، وتطبّق عليه أحكام الإجازات والراحة الأسبوعية والعطل والعمل الإضافي، وتلزم بتسجيله في التأمينات **كعامل لبعض الوقت**. مكافأة نهاية الخدمة **غير مذكورة** في ما قرره الوزير، فهي سؤال للمحامي.
- **التأمينات:** لا يوجد ملف شهري رسمي يرفعه صاحب العمل للاشتراكات. التأمينات تحسب من الأجور المسجلة لديها وتصدر **فاتورة**؛ صاحب العمل يحدّث الأجور في بوابتها. الأنفع لنا: كشف **مطابقة** مع الفاتورة، و**قائمة تغيّر الأجور** التي يجب تحديثها في التأمينات.
- **مدد / حماية الأجور:** الملف الذي يُرفع في مدد هو **ملف البنك بعد معالجته وتوقيعه**، فلا نستطيع إنتاج "ملف مدد" بأنفسنا. ما ننتجه هو ملف الرواتب للبنك بالحقول التي تطلبها الوزارة (الأساسي، السكن، الإضافات، الحسومات، رقم الهوية). **ملفنا الحالي `wps.rs` بصيغة الإمارات (EDR/SCR) وليس بالصيغة السعودية**: يجب تصحيحه.
- **طرق الدفع:** الحساب البنكي داخل المملكة، **بطاقة الرواتب**، وحساب في **بنك خارجي** (رمز SWIFT) كلها داخل ملف حماية الأجور. **النقد** خارج النظام ولا يجوز إلا باستثناء من الوزير؛ من يُدفع له نقدًا يظهر في مدد مخالفةً "لم يتم الدفع" ويُبرَّر.
- **مسير تجريبي:** لا يوجد أي قيد نظامي. الشرط الوحيد عندنا: لا يُصدَّر منه ملف بنك.
- **(إضافة) فحص مدد للأساسي (q788-1):** دليل مدد يقارن الأجر الأساسي في ملف حماية الأجور بـ**الأجر الأساسي المسجل في التأمينات** (لا الأجر الخاضع كاملًا) عند حد +20%. والتأمينات تسجّل الأجر **مفصّلًا**: أساسي، سكن، عمولات. لذلك نخزّن **الأساسي المسجل في التأمينات** منفصلًا ونقارن به. حد النصف نصّه "أقل من الأجر المسجل في التأمينات بـ50%" (بدون كلمة "الأساسي")، فنقارنه بالأجر المسجل كاملًا لأنه يلتقط حالات أكثر. التفاصيل §11.
- **(إضافة) ملف التأمينات:** لا يوجد ملف اشتراكات شهري. لكن بوابة التأمينات فيها خدمة **تحديث الأجور الشهرية** بتنزيل ملف Excel من البوابة وتعديله ورفعه. أعمدة هذا الملف **غير منشورة** (UNVERIFIED). **مدد** لا يقبل ملفنا كما هو: يقبل الملف بعد أن **يعالجه البنك ويختمه إلكترونيًا**. التفاصيل §12.

## Sources

| ID | Source | URL | Accessed |
|----|--------|-----|----------|
| P1 | Labor Law, consolidated text, Bureau of Experts (Arts. 2, 5, 98, 119, 120; §13: Arts. 61, 69, 70, 90–94, 116, 117) | https://laws.boe.gov.sa/BoeLaws/Laws/LawDetails/08381293-6388-48e2-8ad2-a9a700f2aa94/1 | 2026-12-26 (text read again 2026-12-27) |
| P2 | Implementing Regulation of the Labor Law and annexes, HRSD PDF 2025-04: Reg. Art. 27 (part-time and flexible work) and the part-time contract model (pages 95–97) | https://www.hrsd.gov.sa/sites/default/files/2025-04/%D8%A7%D9%84%D9%84%D8%A7%D8%A6%D8%AD%D8%A9%20%D8%A7%D9%84%D8%AA%D9%86%D9%81%D9%8A%D8%B0%D9%8A%D8%A9%20%D9%84%D9%86%D8%B8%D8%A7%D9%85%20%D8%A7%D9%84%D8%B9%D9%85%D9%84%20%D9%88%D9%85%D9%84%D8%AD%D9%82%D8%A7%D8%AA%D9%87%D8%A7.pdf | 2026-12-27 |
| P3 | Social Insurance Law, Royal Decree M/273 of 26/12/1445H, official English translation by the Bureau of Experts (hosted by MISA) | https://misa.gov.sa/app/uploads/2025/07/Social-Insurance-Law.pdf | 2026-12-27 |
| P4 | GOSI awareness platform, employer journey (new law; detailed bill) | https://awareness.gosi.gov.sa/businessJourney.html | 2026-12-27 |
| P5 | HRSD, user guide of the wage protection system on Mudad (PDF, file folder 2025-05; cover says 2023) | https://www.hrsd.gov.sa/sites/default/files/2025-05/dlyl-almstkhdm-mlf-hmayt-alajwr.pdf | 2026-12-27 |
| P6 | HRSD / MoL, "WPS Wages File Specification" (21 pages, folder 2017-06; format agreed with banks 2012) | https://www.hrsd.gov.sa/sites/default/files/2017-06/WPS%20Wages%20File%20Technical%20Specification.pdf | 2026-12-27 |
| P7 | GOSI Online, "Contribution" services page (older portal) | https://www.gosi.gov.sa/GOSIOnline/Contribution_&locale=en_US | 2026-12-27 |
| — | Already in `saudi-labor-rules.md`: S9–S11 (GOSI rates), S13 (Mudad upload service), S19 (WPS program page), S20 (violations schedule 112377) | see that file | 2026-12-07 / 2026-12-17 |
| P8 | GOSI, "User guide – Monthly wage update Service", version 2.1 (4 pages, "Public") | https://cmsgosi.gosi.gov.sa/sites/en/eServices/Documents/Monthlywageupdateen.pdf | 2026-12-27 |
| P9 | GOSI form "تحديث أجور الموظفين" (wage-variables data for Saudi workers in GCC states, 2 pages, with guidance "العناصر الخاضعة لحسم الاشتراكات") | https://cmsgosi.gosi.gov.sa/SystemsAndRegulations/RequiredDocuments/Documents/WageVariablesDataForSaudiWorkersInGCCAR.pdf | 2026-12-27 |
| P10 | GOSI, learning guide for new workers 2026 ("الأجر الخاضع للاشتراك": basic, housing, monthly commissions) | https://cmsgosi.gosi.gov.sa/MediaCenter/MediaReleases/Documents/LearningGuide2026.pdf | 2026-12-27 |
| P11 | HRSD service page "رفع ملف حماية الأجور" (page last updated 2026-12-15) | https://www.hrsd.gov.sa/ministry-services/services/wage-protection-file-upload-service | 2026-12-27 |
| P12 | Gulf News, "Saudi Arabia flags unreasonable wages and delayed payments as payroll violations" (press, last updated 2025-08-15; attributes to HRSD, no circular number) | https://gulfnews.com/world/gulf/saudi/saudi-arabia-flags-unreasonable-wages-and-delayed-payments-as-payroll-violations-1.500233626 | 2026-12-27 (secondary source only) |
| X1 | Not Saudi, used only to identify our current file layout: UAE WPS "SIF" guides (Mashreq bank; Dubai Islamic Bank) | https://netbanking.mashreqbank.com/B001/WPS_File_Format_eng.html · https://www.dib.ae/docs/default-source/wps-guidelines/wps-file-format-reference-guide_v1-1.pdf | 2026-12-27 (search result summaries, pages not opened) |

Not readable with our tools: gosi.gov.sa (JavaScript; the FAQ page returned an empty body), mudad.com.sa, qiwa.sa.

---

## 1. Part-time work (العمل لبعض الوقت)

### 1.1 Rules

| ID | Rule | Quote (≤15 words) | Source | Confidence |
|----|------|-------------------|--------|------------|
| R-PT-01 | **Definition:** a worker who is not full-time and works fewer hours than **half the establishment's usual daily hours**, whether he works every day or some days of the week | "ساعات عمل تقل عن نصف ساعات العمل اليومية المعتادة لدى المنشأة" | Labor Law Art. 2 (P1) | HIGH |
| R-PT-02 | A full-time worker whose hours are cut **collectively and temporarily** (economic, technical, structural reasons) is **not** part-time | "لا يعد العاملون طوال الوقت الذين يتأثرون بتخفيض جماعي ومؤقت" | Art. 119 (P1) | HIGH |
| R-PT-03 | The Labor Law applies to part-timers **only** for safety, occupational health, work injuries **and what the minister decides** | "العاملين بعض الوقت في حدود ما يتعلق بالسلامة والصحة المهنية وإصابات العمل وما يقرره الوزير" | Art. 5(5) (M/46) and Art. 120 (P1) | HIGH |
| R-PT-04 | What the minister decided: the contract must be **written and fixed-term** and state the hours, which must stay below half the usual daily hours | "يجب أن يكون عقد العمل لبعض الوقت مكتوبًا، ومحدد المدة" | Reg. Art. 27 first (1) (P2) | HIGH |
| R-PT-05 | Renewal for the same period or a period the parties agree | "يجوز تجديد عقد العمل لبعض الوقت لمدة مماثلة" | Reg. Art. 27 first (2) | HIGH |
| R-PT-06 | Ending the contract without a legitimate reason: the other party may claim **the wages of the rest of the term** as compensation, unless agreed otherwise | "أن يطالب بأجور بقية مدة العقد على سبيل التعويض" | Reg. Art. 27 first (3); model contract cl. 5(4) | HIGH |
| R-PT-07 | Part-timers are under the Labor Law for **leave, weekly rest, official holidays and overtime** | "يخضع العاملون لبعض الوقت لأحكام نظام العمل فيما يتعلق بالإجازات" | Reg. Art. 27 first (4) | HIGH |
| R-PT-08 | Annual leave in the model contract: **at least 21 days** (30 after five years), paid in advance, as Art. 109 — days, not pro-rated hours. Maternity, nursing breaks, Iddah are also in the model | model contract, section 3 cl. 3, 5–8 | P2 pp. 96–97 | HIGH (model text) |
| R-PT-09 | Overtime in the model: hours above the contract's hours are paid at the hourly wage **plus 50% of the basic wage**; time off instead only with the worker's consent (Reg. Art. 22 bis) | model contract, section 2 | P2 p. 96 | HIGH (model text) |
| R-PT-10 | **GOSI:** the employer must register the worker with GOSI **as a part-time worker** and pay contributions under GOSI's rules | "يلتزم الطرف الأول بتسجيل الطرف الثاني كعامل لبعض الوقت" | model contract section 3 cl. 4 (mandatory clause); Reg. Art. 27 first (5) | HIGH (the duty); **UNVERIFIED** (whether rates or the minimum wage differ for part-timers: no GOSI text read) |
| R-PT-11 | **Saudization:** a Saudi part-timer counts in Nitaqat at the programme's own weighting, if registered with GOSI as part-time | "على أن يتم تسجيله لدى المؤسسة العامة للتأمينات الاجتماعية كعامل لبعض الوقت" | Reg. Art. 27 first (5) | HIGH (the condition); weighting UNVERIFIED (out of scope) |
| R-PT-12 | **End-of-service award:** not in the minister's list (R-PT-07) and the part-time model has **no** EOS clause. Our reading: no statutory EOS for a part-timer unless the contract grants it | — (silence of Reg. Art. 27 and the model) | P1 Art. 5(5), P2 | **MEDIUM** — lawyer question Q-PT1 |
| R-PT-13 | **Probation and notice:** the model has no probation clause and ends by expiry, resignation or written agreement; Art. 80 / 81 cases apply | model contract section 5 | P2 p. 97 | MEDIUM (model only) |
| R-PT-14 | **WPS:** part-timers are paid through WPS like everyone: compliance counts every worker registered with GOSI (R-WPS-05), and the part-timer must be registered | — | `saudi-labor-rules.md` R-WPS-05; R-PT-10 | MEDIUM |
| R-PT-15 | **Qiwa documentation** of a part-time contract (a separate contract type, or the normal contract with hours) | — | not found | **UNVERIFIED** |

### 1.2 Flexible work (العمل المرن) is a different thing

Reg. Art. 27 second (P2): hourly wage, **Saudis only** ("تقتصر عقود العمل بنظام العمل المرن على السعوديين فقط"), no paid leave
and **no EOS** owed, no probation, GOSI **annuities and occupational hazards** branches, hours above 95 a month are overtime, at most
160 hours a month per employer, contract electronic and documented on the ministry's portal, at most one year. HIGH.
It is not a kind of part-time contract and should not share its rules.

### 1.3 What the threshold means for the data

- The test is relative: "half the usual **daily** hours **of the establishment**". With the usual 8-hour day (Art. 98), a part-timer
  works **fewer than 4 hours a day**. The establishment's usual day is therefore an input, not a constant.
- Open (Q-PT2): a worker on three full days a week — part-time ("some days of the week"), or full-time days on fewer days? The text
  compares hours with the **daily** figure; the model contract lets the hours be written daily **or** weekly. We cannot settle it.
- Therefore the kind is **declared** (it is what the written contract says), and the hours only **warn**, they never decide.

## 2. GOSI monthly contributions: file or portal?

| ID | Rule | Quote (≤15 words) | Source | Confidence |
|----|------|-------------------|--------|------------|
| R-GF-01 | The employer submits contributory-wage data **within the time and by the method GOSI sets** — the law prescribes no file | "submit to the Organization the data of contributory wages or salaries" | P3 Art. 8(4) | HIGH |
| R-GF-02 | The employer pays **both shares** and alone answers to GOSI; he may deduct the employee share at each payday | "shall bear the sole responsibility towards the Organization for such payment" | P3 Art. 9(1) | HIGH |
| R-GF-03 | Late payment: **2% of the amount due per month** of delay or part of it | "2 percent of the due contribution amount for each month of delay" | P3 Art. 9(3) | HIGH |
| R-GF-04 | Six months unpaid suspend coverage and the counting of periods | — | P4; `saudi-labor-rules.md` R-GO-09 | HIGH |
| R-GF-05 | GOSI issues a **detailed bill** in which the employer sees each contributor's rates | "الفاتورة التفصيلية والاطلاع على نسب الاستقطاع الخاصة به" | P4 | HIGH (the bill exists) |
| R-GF-06 | Establishment bills and receipts are viewed and paid on GOSI Online | "The employer or supervisor can see establishment bills" | P7 | MEDIUM (older portal page) |
| R-GF-07 | **No official monthly contributions upload layout was found.** Contributions follow from the wages registered at GOSI; changes are made per contributor in GOSI's channels (portal, or a GOSI-run integration for HR systems, `gov-integrations.md` §3). Second pass: GOSI's portal **does** have a bulk **wage update** by Excel (download from the screen, edit, upload, "Start Processing"); its columns are not published (§12.1) | — | absence in P3, P4, P7; P8 for the wage update | HIGH that a wage-update Excel exists (P8); **UNVERIFIED** its columns; MEDIUM that the bill is computed by GOSI |
| R-GF-08 | Contribution base = basic wage; the regulation may add allowances (housing); **minimum** = the minimum set by the competent authority; **maximum 45,000 SAR** | "shall be forty-five thousand riyals (SAR 45,000) per month" | P3 Art. 8(1)–(2) | HIGH (max); minimum still UNVERIFIED (R-GO-07) |
| R-GF-09 | Mudad compares the WPS basic wage with the **basic registered at GOSI** (more than 20% above is a violation) and with "the wage registered at GOSI" (below it by 50% is a violation): GOSI wages must be kept current, **per component** (§11) | see R-MD-07, §11 | P5 | HIGH (above band); MEDIUM (what the below band compares with) |

### 2.1 Rates in force (confirms `saudi-labor-rules.md` §8, now with the law's own text)

| Branch | Saudi, old law | Saudi, new law (no contribution period before 3 Jul 2024) | Non-Saudi | Source |
|--------|----------------|-----------------------------------------------------------|-----------|--------|
| Annuities | 9% + 9% | Total 18% first 12 months, then +1 point a year to 22% (each side half): **10% + 10% from Jul 2026** | — | P3 decree clause Third (1)–(2); S9–S11 |
| Occupational hazards | 2% employer | 2% employer | 2% employer | P3 Art. 29(1); S10/S11 |
| Unemployment (SANED) | 0.75% + 0.75% | 1.5% split 50/50 = 0.75% + 0.75% | — | P3 resolution clause Third (6); S11 |
| **December 2026 totals** | employee 9.75%, employer 11.75% | employee **10.75%**, employer **12.75%** | employer 2% | derived, matches `gosi.rs` defaults |

**Who is "new law" (finding for our code):** the decree excludes "contributors who have contribution periods prior to the effective
date" (P3 decree clause Second (1)). It is the person's **history anywhere**, not his hire date at this company. `gosi.rs` derives
`SAUDI_NEW` from `hire_date >= 2024-07-03` (module docs, D7), so a Saudi hired by us in 2025 who contributed elsewhere before July
2024 is charged new-law rates. GOSI shows a contributor's history on the contributor's periods-and-wages certificate (P4). See the
field `gosi_prior_periods` in §6 and issue `reports/issues/2026-12-27_wps-layout-and-gosi-regime.md`.

## 3. Mudad wage protection: what is uploaded, and by whom

| ID | Rule | Quote (≤15 words) | Source | Confidence |
|----|------|-------------------|--------|------------|
| R-MD-01 | What the employer uploads in Mudad is the wage file **processed by the bank** (monthly or weekly), or the bank-processed **settlements** file | "رفع ملف حماية الأجور الشهري أو الأسبوعي المعالج من البنك" | P5 (general features) | HIGH |
| R-MD-02 | The flow: establishment prepares the wages file → bank pays, adds the transaction results and **digitally signs** → establishment uploads the signed file to WPS | "the banks should digitally sign the File" | P6 §1.6 (6)–(9), Figure 1 | HIGH (2017 spec; P5 confirms the bank step) |
| R-MD-03 | The file **to the bank** follows the bank's own agreement "with minimum WPS required fields"; only the **output** file must follow the WPS spec | "based on the agreement between the bank and establishment with minimum WPS required fields" | P6 §1.6 (2)–(3) | HIGH |
| R-MD-04 | Upload page choices: wage type **wages** or **settlements**; month and year; file type **monthly** or **weekly** | — | P5 "تعريف حقول صفحة رفع الملف" | HIGH |
| R-MD-05 | **Settlements** = money other than the monthly / weekly wage (wages more than 90 days late, overtime pay, housing paid in advance); in a settlements file basic = 0 and housing or other earnings must be > 0 | — | P5 definitions and validation table | HIGH |
| R-MD-06 | Housing column = **0** when housing is paid in advance yearly or half-yearly, not due, or provided in kind | — | P5 content-group table | HIGH |
| R-MD-07 | Checks Mudad runs on a successful file (P5): total ≠ basic + housing + other − deductions → error; deductions **> 50% of total earnings** → alert needing justification; basic **> GOSI basic by 20%** (except workers over 50) → violation; basic **< 50% of GOSI wage** → violation; worker **not registered** under the establishment (GOSI / HRSD) → violation; **not paid** or failed transfer → violation; **paid twice** in a month → alert without justification; more than **30 days** since the last monthly wage → red alert. Second pass: the guide has **one more alert**, apart from the GOSI bands: the wage paid now is below **50% of the wage recorded in the programme** for that worker (the WPS's own earlier record, not GOSI) → alert in the processing report. The exact wording of the GOSI bands is in §11.1 | (tables "تنفيذ لوائح العمل" and "تنبيهات السجلات") | P5 | HIGH (as written in the guide) |
| R-MD-08 | Justifications: the employer justifies a violation; Mudad sends it to the worker to accept or reject; "new employee" and "work ended" are checked against GOSI and not sent to the worker; no answer in the set period → up to **10%** of the establishment's workers accepted | — | P5 "آلية التبريرات" | HIGH (guide text); the period is set by the system admin (unknown) |
| R-MD-09 | Mudad payroll / partner upload by an HR system: not public | — | `gov-integrations.md` §2 | UNVERIFIED |

### 3.1 The WPS file fields (P6 §1.8, Figures 3–6; repeated in P5 2025)

Format: **text file (.txt, called CSV in the spec), values separated by TAB**, one language per file, SAR only; a line starting with
`-` ends the data (P6 §1.4 (2)–(3), §1.7 (2)). The figures show the tags as a first row of each group, values below. Dates YYYYMMDD,
Hijri or Gregorian. P6's text says amounts as `1234567890123,12` but its own example file (Figure 6) uses `10000.00`: follow the bank.

**Header group (once):**

| Order | Tag | Meaning | Format (P6 table 2) | Filled by | Our source |
|-------|-----|---------|---------------------|-----------|-----------|
| 1 | `[DEST-ID]` | SARIE id of the establishment's bank | 4!A | establishment | `legal_entities.payroll_bank_sarie_id` |
| 2 | `[ESTB-ID]` | Establishment id at that bank | 10d (bank's own) | establishment | **missing** (new legal-entity field) |
| 3 | `[BANK-ACC]` | Establishment account to debit | 24!X | establishment | `legal_entities.payroll_iban_enc` |
| 4 | `[32A-CCY]` | Currency | 3!A = `SAR` | establishment | constant |
| 5 | `[32A-VAL]` | Value date (not before the sending date) | 8!d | establishment | export input |
| 6 | `[32A-AMT]` | Total = sum of `[32B-AMT]`; wrong total → whole file rejected | 15d | establishment | computed |
| 7 | `[D-DATE]` | Debit date (optional; between sending and value date) | 8!d | establishment | export input |
| 8 | `[FILE-REF]` | Unique per establishment for ever; duplicate → whole file rejected | 16x | establishment | new: stored per export |
| 9 | `[FILE-REJCDE]` | Rejection code | 6!A | bank | empty |
| 10 | `[MOL-ESTBID]` | MHRSD establishment number "office-sequence" | 2d-15d | establishment | `legal_entities.mhrsd_establishment_no` |

**Content group (one row per payment):**

| Order | Tag | Meaning | Format | Filled by | Our source |
|-------|-----|---------|--------|-----------|-----------|
| 1 | `[32B-AMT]` | Net paid = BAS + HAL + OEA − DED | 15d | establishment | payslip net |
| 2 | `[59-ACC]` | IBAN (24 local, up to 34 foreign) **or payroll-card PRN (20 digits, same bank as DEST-ID)** | 34X | establishment | employee account (§6) |
| 3 | `[59-NAME]` | Beneficiary name (one language per file) | 4*35z | establishment | employee name AR or EN |
| 4 | `[57-BANK]` | Empty if same bank; else SARIE id; **foreign bank: SWIFT BIC (≤ 11) or bank + branch name** | 4*35x | establishment | derived from IBAN / stored BIC |
| 5 | `[70-DET]` | Payment description ("Salary November 2026") | 4*35z | establishment | run month |
| 6 | `[RET-CODE]` | Return code | 6!A | bank | empty |
| 7 | `[MOL-BAS]` | Basic wage of the month | 12d | establishment | payslip basic |
| 8 | `[MOL-HAL]` | Housing allowance of the month (0 per R-MD-06) | 12d | establishment | payslip housing line |
| 9 | `[MOL-OEA]` | Other earnings (transport, overtime, bonus, leave pay…) | 12d | establishment | other additions |
| 10 | `[MOL-DED]` | Deductions (GOSI share, unpaid leave, penalties, loans…) | 12d | establishment | all deductions |
| 11 | `[MOL-ID]` | National id (1…) or iqama (2…) | 10d | establishment | employee id number |
| 12–14 | `[TRN-REF]` `[TRN-STATUS]` `[TRN-DATE]` | Bank transaction reference, Success / Fail, date | 16x / 8a / 8d | bank | empty |

### 3.2 How this differs from what we produce today (`backend/crates/payroll/src/wps.rs`)

| Point | Our file today | Saudi WPS (P5, P6) | Effect |
|-------|----------------|---------------------|--------|
| Layout family | `EDR` rows + one `SCR` control row, comma separated | Header group + content group, TAB separated | `EDR` / `SCR` is the **UAE** WPS "SIF" layout (X1). No Saudi official source uses it |
| Wage split | `fixed` (net minus variable) and `variable` | `MOL-BAS`, `MOL-HAL`, `MOL-OEA`, `MOL-DED` | Mudad checks basic against GOSI and deductions against 50%: without the split every row can be flagged (P5's own "common mistake": basic must hold basic only) |
| Days, leave days | sent | not in the Saudi file | drop |
| Name, payment description | not sent | `[59-NAME]`, `[70-DET]` | add |
| Bank of the beneficiary | `bank code` | `[57-BANK]` empty / SARIE / SWIFT BIC | add foreign-bank case |
| File reference | `run ref` | `[FILE-REF]` unique **for ever** per establishment | store each issued reference; never reuse (also not for a trial) |
| Payroll card | not possible | PRN in `[59-ACC]` | add |
| Skip "no IBAN" | skipped with a reason | same need | keep, plus a reason for cash (§4) |

## 4. Payment methods under WPS

| ID | Rule | Quote (≤15 words) | Source | Confidence |
|----|------|-------------------|--------|------------|
| R-PM-01 | Wages are paid into workers' accounts **through banks approved in the Kingdom**; only the minister may exempt | — | Art. 90(2); `saudi-labor-rules.md` R-WPS-02 | HIGH |
| R-PM-02 | **Bank account in KSA** (IBAN, 24 characters) | "IBAN – 24 digit for local banks" | P6 content table | HIGH |
| R-PM-03 | **Payroll card** (prepaid account): its Prepaid Record Number goes in the account field and must be at the establishment's own bank | "the Prepaid Record Number (PRN) must appear in this field" | P6; P5 names "رقم بطاقة الراتب" in the account field | HIGH |
| R-PM-04 | **Account at a bank outside KSA**: allowed in the file — IBAN up to 34 and the foreign bank's SWIFT code | "SWIFT Bank Identifier Code (BIC) of the foreign bank must be stated" | P6; P5 (bank outside the Kingdom → SWIFT code) | HIGH (file format). Whether every Saudi bank offers it: bank-specific |
| R-PM-05 | **Cash** is not a WPS method. Paying outside approved bank accounts, without the minister's exemption, is a listed violation (300 SAR per worker) | — | S20 row 36; `saudi-labor-rules.md` R-WPS-09, §14 row 7a | HIGH |
| R-PM-06 | **How a non-bank worker is "reported":** he is not in the file. Mudad matches the file against GOSI and raises "worker not paid" for him; the employer justifies it and the worker accepts or rejects (R-MD-08). Exclusions that need no file row: new expatriates in their first 90 days, leave abroad, court cases — justified | — | P5; S19 (R-WPS-05) | MEDIUM-HIGH |
| R-PM-07 | Cheque: no source allows it | — | §14 row 7a | HIGH (already removed in our code) |

Our code already enforces R-PM-05 for **payments** (`payments.rs` `offered_methods`: `BANK_TRANSFER`, plus `CASH` only with the
tenant's recorded exemption, T-0229). What is missing is the employee's **standing destination** (where the salary goes), so the
summary (S1/S8) and the bank file (S9) can tell a payroll card or a foreign account from a missing account.

## 5. Trial payroll before go-live

No official text found that regulates, forbids or requires a trial payroll calculation. It is an internal calculation; nothing is paid
and nothing is reported (**HIGH that no WPS / GOSI duty attaches to a calculation that is never paid**; based on R-MD-01/02: only a
bank-processed file counts in Mudad). Two practical constraints follow from the sources:
- a trial must never produce a bank file: a trial file paid by mistake would be a real payment, and a second real payment in the
  month shows as "paid twice" (R-MD-07);
- a `[FILE-REF]` may never be reused (R-MD-02 / P6), so a trial must not consume or reserve references.
Personal data in a trial run gets the same protection as in a live run (PDPL; `pdpl-checklist.md`).

---

## 6. Decisions: options and recommendations

| # | Open point | Options | **Recommended** | Why |
|---|------------|---------|-----------------|-----|
| D1 | Where `employment_kind` lives | (a) on `employees`; (b) on `contracts` | **(b) contracts** | It is a property of the written contract (R-PT-04), changes only with a new contract, and the contract already holds `weekly_hours` and `contract_type`. T-0211 slice 3 (other contract kinds) must reuse this column, not add a second one |
| D2 | Values | (a) FULL_TIME / PART_TIME; (b) + FLEXIBLE now | **(a)**, enum open for FLEXIBLE later | Flexible work has its own rules (no leave pay, no EOS, hourly, Saudis only, §1.2); building it is a new card, not S8 |
| D3 | Who decides the kind | (a) declared by HR; (b) derived from hours | **(a) declared + warning** | The threshold is relative and open (Q-PT2); the contract is the legal fact. Warn when PART_TIME hours ≥ half of the usual day, or FULL_TIME hours < half |
| D4 | Fixed term for part-time | (a) DB CHECK `PART_TIME ⇒ contract_type = FIXED`; (b) warning | **(a) CHECK** | Reg. Art. 27 first (1) is mandatory text (HIGH); existing rows default to FULL_TIME so the check cannot fail on deploy |
| D5 | Part-time EOS | (a) no EOS by default, company may grant it in the contract; (b) full Art. 84 EOS | **(a)**, setting per contract `eos_applies` default **true for FULL_TIME, false for PART_TIME**, HR can switch on; lawyer Q-PT1 | Silence of the minister's list (R-PT-12, MEDIUM). A wrong "no" underpays, so the screen tells HR to confirm with the contract. **FULL_TIME may not be set to false** (Arts. 84, 8: §14, u822-21) |
| D6 | Part-time leave, holidays, overtime | (a) same rules as full-time; (b) pro-rated | **(a) same rules** (days; pay at his own wage) | R-PT-07, R-PT-08 (HIGH) |
| D7 | Part-time GOSI rates | (a) same as full-time by nationality + regime; (b) own rate rows | **(a)** until GOSI text is read | No source for a difference (R-PT-10 UNVERIFIED); our rates are data, so a later row can change it |
| D8 | Salary destination per employee | (a) one enum on `employees` + account fields; (b) a separate accounts table (several accounts) | **(a)** now: `BANK_ACCOUNT_KSA` / `PAYROLL_CARD` / `FOREIGN_BANK_ACCOUNT` / `CASH` | One destination per salary is what WPS carries; split salaries are not a need we have. `CASH` only selectable while the tenant's exemption setting is on (same rule as `payments.rs`) |
| D9 | Mapping to the run summary | keep `BANK_TRANSFER` / `NO_BANK_ACCOUNT` or show destinations | **Show destinations**: the four values + `MISSING_ACCOUNT` (a bank destination without a usable account) | S1/S8 "per payment method"; the bank file skips exactly `CASH` and `MISSING_ACCOUNT` |
| D10 | "Mudad layout" export | (a) build a Mudad file; (b) build the Saudi WPS bank file + a Mudad pre-check | **(b)** | The Mudad upload is the bank-signed output (R-MD-01/02): we cannot and must not produce it. A pre-check that runs R-MD-07 before the file goes to the bank saves violations |
| D11 | Our bank file | (a) keep EDR/SCR; (b) replace with the Saudi WPS layout (§3.1) as the default; bank-specific variants via T-0204 slice 2 | **(b)** | §3.2. Also define `[ESTB-ID]` and the stored file references |
| D12 | "GOSI file" | (a) wait for an official layout; (b) reconciliation sheet + wage-change list (Excel) | **(b)** | No layout exists publicly (R-GF-07); what the employer must do monthly is keep GOSI wages current (R-GF-01, R-GF-09) and check the bill (R-GF-05) |
| D13 | GOSI regime | (a) keep deriving from hire date; (b) store "contribution periods before 2024-07-03" per employee, derive only when unknown | **(b)** | The decree's test is history anywhere (§2.1, HIGH). Unknown → today's derivation with a warning on the employee |
| D14 | Trial run | as card S9 | **Keep S9's design**, and: no bank file, no WPS export, no file reference, watermark "trial" on every export | §5 |
| D15 | S7 "manual salary hold" (seen while reading S9) | — | **Do not build without a judicial instrument**: holding a wage without one is a listed violation | `saudi-labor-rules.md` §14 row 7c, R-WPS-09 (HIGH). Raised to claude-orch, not decided here |

## 7. Field list for the S8 migration (people) — as built in PR #788 (migration `0100_payroll_people_fields.sql`)

Updated 2026-12-27 (d788-1) to match PR #788 head `39a81ea0`. Where the build differs from the first draft of this section, the
"Changed from draft" column says so; the build is the reference now.

General: money in halalas, civil dates as DATE. The two new account numbers are sealed per row with the tenant keyring
(ADR-0013) **without a blind index** (nobody searches by them), and they are never logged or audited: the audit row names only
which field changed. No new table, so no new RLS policy; the three tables keep ENABLE + FORCE and `tenant_isolation`, and the
isolation test of the new columns is in `crates/people/tests/payroll_details_db.rs`. Constant defaults only, so existing rows pass
every new CHECK. Rights: contracts and payroll details are read with `people.employee.read` and written with
`people.employee.write`; the establishment columns with `platform.company.read` / `platform.company.update`. No new permission.

**`contracts`** (column INSERT + UPDATE grants to `app_user`, `app_worker`)

| Column | Type | Rule | Changed from draft |
|--------|------|------|--------------------|
| `employment_kind` | `text NOT NULL DEFAULT 'FULL_TIME'` | CHECK `contracts_employment_kind_check`: `IN ('FULL_TIME','PART_TIME')`. Declared by HR (D3) | — |
| — | table CHECK `contracts_part_time_fixed_term` | `employment_kind <> 'PART_TIME' OR contract_type = 'FIXED'` (R-PT-04). The API answers 400 on field `contract_type`, code `PART_TIME_FIXED_ONLY`, also on an update or renewal that keeps PART_TIME on an open-ended contract | API field and renewal case added |
| `work_days_per_week` | `smallint NULL` | CHECK `contracts_work_days_per_week_check`: 1–7 | — |
| `eos_applies` | `boolean NOT NULL DEFAULT true` | API default on create: true for FULL_TIME, false for PART_TIME, unless HR sends a value (D5). **Not yet read by the EOS calculation** (QA q788-5): the flag has no effect on an award today | the "no effect yet" note |
| (computed) `hours_warning` | API only | `PART_TIME_HOURS_NOT_BELOW_HALF`, `FULL_TIME_HOURS_BELOW_HALF`, `WORK_DAYS_MISSING` (PART_TIME without work days). Test in whole numbers: daily hours < half the usual day ⇔ `2 × weekly_hours < usual_daily_hours × work_days_per_week`. A warning, never a refusal (D3) | new: the warning is named |

**`legal_entities`** (column INSERT + UPDATE grants to `app_user`, `app_worker`)

| Column | Type | Rule | Changed from draft |
|--------|------|------|--------------------|
| `usual_daily_hours` | `smallint NOT NULL DEFAULT 8` | CHECK 1–8 (Art. 98); the "usual daily hours of the establishment" of R-PT-01 | — |
| `bank_establishment_id` | `text NULL` | CHECK `^[0-9A-Za-z]{1,24}$`; WPS `[ESTB-ID]`; company configuration, not personal data | — |

**`employees`** (column UPDATE grants only: a new employee starts with the defaults)

| Column | Type | Rule | Changed from draft |
|--------|------|------|--------------------|
| `salary_destination` | `text NOT NULL DEFAULT 'BANK_ACCOUNT_KSA'` | CHECK `IN ('BANK_ACCOUNT_KSA','PAYROLL_CARD','FOREIGN_BANK_ACCOUNT','CASH')`. CASH → 409 `CASH_NOT_EXEMPT` while the company has not recorded `payroll.cash_exemption_reference` and `payroll.cash_exemption_date` (same rule as payments, T-0229). The Mudad pre-check also flags a CASH person when the exemption was later removed | — |
| `iban_enc`, `iban_bidx` (exist) | — | The **Saudi** IBAN only (BANK_ACCOUNT_KSA). A Saudi IBAN entered as a foreign account is refused (`SAUDI_IBAN`) | **changed**: the foreign account no longer shares the IBAN column |
| `payroll_card_number_enc` | `bytea NULL` | CHECK octet length 29–512 (sealed). Input: exactly 20 digits, spaces allowed (`INVALID_FORMAT`); only with PAYROLL_CARD (`NOT_FOR_DESTINATION`) | **renamed** from `payroll_card_prn_enc`; **no** `_bidx` column |
| `foreign_account_enc` | `bytea NULL` | CHECK octet length 29–512 (sealed). Input: 1–34 letters and digits, spaces allowed; if it looks like an IBAN, its mod-97 check digits must pass; only with FOREIGN_BANK_ACCOUNT | **new** column (the draft reused `iban_enc`) |
| `foreign_bank_bic` | `text NULL` | CHECK `^[A-Z]{6}[A-Z0-9]{2}([A-Z0-9]{3})?$` (8 or 11) | — |
| `foreign_bank_name` | `text NULL` | CHECK length 1–140; shown in clear, so the API text warns never to put a number there | — |
| — | no DB check | A destination without its account is allowed (an incomplete file); the payroll reads it as `MISSING_ACCOUNT` and the bank file skips the person with that reason | — |
| `gosi_prior_periods` | `boolean NULL` | true = periods before 2024-07-03 anywhere (old law), false = none (new law), NULL = derive from hire date as before (D13). `GosiRegime::of(nationality, hire_date, gosi_prior_periods)`; a non-Saudi is always NON_SAUDI | — |
| `gosi_registered_wage` | `bigint NULL` | CHECK `>= 0` (API: `NEGATIVE`). Defined as the **contributory** wage registered at GOSI. **Read by the Mudad pre-check as if it were the GOSI basic: see §11 (q788-1) — the field needs a split** | **finding** (§11) |
| `gosi_registered_wage_on` | `date NULL` | CHECK `employees_gosi_registered_wage_pair`: `num_nulls(gosi_registered_wage, gosi_registered_wage_on) IN (0,2)` (API: `BOTH_OR_NONE`) | — |

API: `GET` / `PUT …/employees/{id}/payroll-details` (full replace, no `version` yet: QA q788-8), answers with
`Cache-Control: no-store`. The read returns `has_iban` (never the IBAN itself), `account_complete` (false for CASH), and the
decrypted card number / foreign account to `people.employee.read`, the same exposure as the IBAN on the employee record today.
A change of destination raises BANK_ACCOUNT_CHANGED (T-0130 D6).

Run summary (S1): `by_salary_destination` (five values in fixed order: the four destinations + `MISSING_ACCOUNT`, also with 0
people) and `by_employment_kind` (FULL_TIME then PART_TIME, by the contract that pays the run's last day; FULL_TIME without one);
both add up to `counts.included` and are withheld with `breakdown_withheld`, like `by_payment_method`.

## 8. Export layouts for S9 — exact

### 8.1 Saudi WPS bank file (replaces the EDR/SCR export; right `payroll.run.export`, LOCKED runs only, never for a trial)
- Name `WPS_<mhrsd_establishment_no>_<YYYY-MM>_<file_ref>.txt`, UTF-8, CRLF, TAB separated, header group rows then content group rows
  exactly as §3.1 (tags row + values row for the header; tags row + one row per employee for the content); bank-filled columns empty.
- One language per file (input `language: ar | en`), amounts with 2 decimals, dot separator by default (bank variant may switch to
  comma), dates Gregorian YYYYMMDD by default.
- Included: `BANK_ACCOUNT_KSA`, `PAYROLL_CARD`, `FOREIGN_BANK_ACCOUNT` with a usable account and net > 0. Skipped with a reason
  (existing `SkipReason` + `CASH`, `MISSING_ACCOUNT`, `PRN_NOT_AT_PAYROLL_BANK`).
- Checks before writing: BAS + HAL + OEA − DED = net for every row; header total = sum; `[FILE-REF]` new (stored with run, time,
  who, record count, total — never the content); IBAN mod-97.
- Wage type input `WAGES | SETTLEMENTS`: SETTLEMENTS puts BAS = 0 (R-MD-05), for later money paid apart (earlier months, final
  settlement amounts if paid through WPS).

### 8.2 Mudad pre-check (read only; JSON + the same as an Excel sheet)
Per employee in the file: the R-MD-07 checks that we can compute — deductions > 50% of earnings, basic vs the **GOSI basic**
(> +20% unless the worker is over 50) and basic vs the **whole wage registered at GOSI** (< 50%) — corrected 2026-12-27, see §11
(the first draft said `gosi_registered_wage` for both) —, net ≠ split, no file row for an active employee (would show "not
paid"), two payments in the month, more than 30 days since the last paid month. Each with a short reason. No GOSI or Mudad call.

### 8.3 GOSI sheets (Excel via rust_xlsxwriter; right `payroll.run.export`; not an upload file)
- **Contributions of the month** (one row per employee in the run): employee code, name, id number (masked unless the reader has the
  identity right), nationality, regime (`SAUDI_LEGACY` / `SAUDI_NEW` / `NON_SAUDI`, with "derived" mark), employment kind,
  contributory wage used (basic + housing, capped 45,000), annuities employee / employer, SANED employee / employer, hazards employer,
  total employee, total employer; totals row. Used to compare with GOSI's detailed bill (R-GF-05).
- **Changes to make at GOSI** (only rows with something to do): joined this month (no previous run), left this month (service ended),
  contributory wage this month ≠ `gosi_registered_wage` (old, new, difference), part-time registration needed (PART_TIME with no
  confirmation date). One action column in words. Second pass (§12.1): give the wage **per component** (basic, housing,
  commissions, total) because that is how GOSI registers it (P9) and how HR types it into GOSI's own wage-update Excel (P8).

### 8.4 Run summary PDF — no official layout; S9 as written (Typst, AR / EN).

## 9. Questions for the lawyer (add to `reports/issues/2026-12-17_questions-for-the-lawyer.md` with the next batch)

- **Q-PT1** Is an end-of-service award due to a part-time worker (Reg. Art. 27 does not list Art. 84)? If the contract is silent?
- **Q-PT2** Does "less than half of the usual daily hours" compare each working day, or the week's hours with half of a week? Is a worker on
  three full days a week part-time?
- **Q-PT3** Does GOSI apply a different minimum contributory wage or rate to a contributor registered as part-time?
- **Q-PT4** May a part-time contract be renewed without limit, given Art. 55(2) (three renewals / four years) for full contracts?

## 10. What was not verified

- Any GOSI official page on gosi.gov.sa (JavaScript); GOSI's own minimum contributory wage and any part-time rule.
- Whether Mudad still accepts every field exactly as in P6 (2017); P5 (2025 folder) repeats the same tags, so we rate them HIGH.
- Mudad's current upload screens and its partner API (mudad.com.sa not readable).
- How Qiwa records a part-time contract; Nitaqat weighting of part-timers.
- Bank-specific input formats (each bank may ask for more than the minimum fields, R-MD-03).
- Second pass: the columns of GOSI's wage-update Excel (§12.1); whether Mudad's live system still uses exactly the P5 wording of
  the two GOSI bands (§11.1); the calendar and start of "over 50" in Mudad and the GOSI rule behind it (R-MB-06).

---

## 11. q788-1: what Mudad's basic-wage check compares (second pass, 2026-12-27)

Question from the claude-qa review of PR #788: our pre-check compares the WPS basic with `gosi_registered_wage`, which is the
contributory wage (basic + housing). What does Mudad compare?

### 11.1 What the official texts say

| ID | Finding | Quote (≤15 words) | Source | Confidence |
|----|---------|-------------------|--------|------------|
| R-MB-01 | **Above band (violation).** Title: basic wage greater than the **basic wage registered at GOSI** by 20%. Description: the worker's basic wage is greater than the basic registered at GOSI by 20%, **except workers aged over 50** | "الأجر الأساسي أكبر من الأجر الأساسي المسجل في التأمينات بـ20%" | P5, table "تنفيذ لوائح العمل على الملفات المرفوعة بنجاح" (text layer read after NFKC) | **HIGH** that the comparison is with the GOSI **basic** |
| R-MB-02 | **Below band (violation).** Title and description: the worker's basic wage is **less than the wage registered at GOSI by 50%**. The word "basic" is **not** used for the GOSI side here | "الأجر الأساسي أقل من الأجر المسجل في التأمينات بـ50%" | P5, same table | HIGH (the wording); **MEDIUM** (whether Mudad means the GOSI basic or the whole registered wage: the guide does not define it) |
| R-MB-03 | **Separate alert, not GOSI:** the wage paid now is below 50% of the wage **recorded in the programme** (WPS's own earlier record) | "أقل من 50% من الأجر المسجل بالبرنامج" | P5, alerts table | HIGH |
| R-MB-04 | **GOSI registers the wage in components**: basic wage, housing allowance, monthly commissions (if any), other allowances, total. Subject to contribution (private sector): basic ("the fixed wage agreed in the contract"), housing, commissions or profit percentage; annual bonuses are not commissions | "الأجر الأساسي: وهو الأجر الثابت المتفق عليه في العقد" | P9 (GOSI form and its guidance); P10 ("راتبك الخاضع للاشتراك": basic, housing, monthly commissions) | HIGH that GOSI holds a **separate basic** figure for each contributor |
| R-MB-05 | The law's base is the basic wage; the regulation may add allowances | "computed on the basis of the basic wage or salary" | P3 Art. 8(1) | HIGH |
| R-MB-06 | Why "over 50" is exempt: GOSI is reported to accept any rise of the contributory wage before age 50 and to limit rises after it, so after 50 the WPS basic can legitimately run ahead of the GOSI basic. The guide itself gives no reason and does not say which calendar or whether "over 50" starts at the 50th or the 51st birthday | — | P5 (the exemption); the reason only from a press summary of GOSI rules (almowaten.net, 2025-01, search result, page not opened); not found in P3 | **UNVERIFIED** (the reason and the calendar) |
| R-MB-07 | 2025 tightening: HRSD announced alerts for "unreasonable" (too high or too low) basic wages, deductions over 50%, basic not recorded for more than 90 days, files more than 20 days late | — | P12 (press, attributes to HRSD; no circular found) | LOW for the exact thresholds; no official text read. Does not change the two GOSI bands |

Arithmetic, as the guide's words read: "greater by 20%" = `basic > 1.2 × GOSI basic`; "less by 50%" = `basic < 0.5 × registered
wage`. Whether exactly 120% or exactly 50% is flagged is not stated (MEDIUM); a strict comparison, as built, is the natural reading.

### 11.2 Answer

- The above band compares the WPS `[MOL-BAS]` with the **GOSI basic**, not with the contributory wage (HIGH). claude-qa's
  q788-1 is right for this band: comparing with basic + housing under-reports. Example: GOSI basic 10,000 + housing 2,500;
  WPS basic 14,000 → Mudad: 14,000 > 12,000 = violation; our code: limit 15,000 = silent.
- The below band names "the wage registered at GOSI" without "basic" (MEDIUM). One correction to the QA note: comparing with the
  **larger** figure (basic + housing) gives a **higher** limit, so it flags **more** people, not fewer. It is the stricter
  choice, not the lenient one. Comparing with the GOSI basic would flag fewer.

### 11.3 Recommended code change (for claude-backend; claude-research does not edit code)

Store what GOSI shows, per component, instead of one total: replace the meaning of `gosi_registered_wage` with two new nullable
halala columns in a new migration (never edit 0100), `gosi_registered_basic` and `gosi_registered_housing` (plus optional
`gosi_registered_commission`), confirmed together with `gosi_registered_wage_on` (`num_nulls` pair rule extended); keep
`gosi_registered_wage` as the **total** (or derive it as the sum) for the GOSI wage-change list. In `mudad.rs`, BASIC_ABOVE_GOSI_WAGE
compares `basic` with `gosi_registered_basic` (`5 × basic > 6 × gosi_basic`) and BASIC_BELOW_HALF_GOSI_WAGE compares `basic` with
the **total** registered wage (`2 × basic < gosi_total`), the literal and stricter reading of R-MB-02; when only the old total is
known (rows entered before the change), report GOSI_WAGE_UNKNOWN for the above band instead of guessing, and keep the below band.
Rename the findings' `limit` docs accordingly, and add the R-MB-03 alert later only if we keep a record of the last WPS wage. For
"over 50", keep today's rule (full Gregorian years at month end > 50): the guide does not define it (R-MB-06), and the only effect
of a stricter reading on our side is an extra pre-check warning for a worker aged 50, never a missed violation. Unit tests: the QA example above (must flag), a row whose basic is inside the band while basic + housing is not (must not flag), the
below-band edge at exactly half, and an old row with only the total (above band = UNCHECKED).

---

## 12. T-0244 S9 research: GOSI monthly file and Mudad acceptance (second pass, 2026-12-27)

### 12.1 GOSI: is there an official monthly contribution file to upload?

| ID | Finding | Source | Confidence |
|----|---------|--------|------------|
| R-GU-01 | **No monthly contribution file.** The law asks the employer to submit contributory-wage data "within the time and by the method" GOSI sets; GOSI computes the bill from the registered wages and the employer pays it | P3 Art. 8(4), 9(1); P4; P7 | HIGH that the law prescribes none; MEDIUM that none exists (GOSI's main site is not readable by our tools) |
| R-GU-02 | **There is a bulk wage update by Excel** in GOSI's portal: contributor services → wages management → either edit per contributor, or download an Excel file, update the wages, upload it, then "Start Processing"; the processed file can be downloaded to check. A change shows in the current month's wage; response time one working day; for employers / facility management | P8 (GOSI user guide v2.1, "Public") | HIGH |
| R-GU-03 | The Excel is **downloaded from the employer's own screen** (pre-filled by GOSI). Its column list is **not published**: P8 has no screenshot of it | P8 | **UNVERIFIED** (columns, sheet name, number format) |
| R-GU-04 | What GOSI registers per contributor (and so what the Excel most likely carries): basic, housing, monthly commissions, other allowances, total, date of change | P9 (GOSI wage-update form for Saudi workers in GCC states — a paper form for another case, used here only for the component list) | HIGH (components); UNVERIFIED that the portal Excel uses the same columns |
| R-GU-05 | GOSI's online API for HR systems ("GOSI integration", `gov-integrations.md` §3) | — | UNVERIFIED (not public) |

**Recommendation (S9):** do **not** invent a "GOSI upload file". Keep D12: build the two sheets of §8.3, with the wage **per
component** (basic, housing, commissions, total) and the date of change, so HR can type or paste the values into the Excel that GOSI
gives them. When a pilot user downloads the real GOSI Excel, record its column headers (headers only, no personal data) in this file,
and then add a "GOSI wage-update" export that fills that exact template. Until then this export stays a reconciliation and to-do
sheet, labelled "not an upload file".

### 12.2 Mudad: does it accept the §3.1 file from our system unchanged?

| ID | Finding | Source | Confidence |
|----|---------|--------|------------|
| R-MU-01 | Mudad's upload service takes a file **electronically stamped** ("مختوم إلكترونيًا") with wages and settlements data; it is processed immediately and matched with GOSI | P11 (page updated 2026-12-15) | HIGH |
| R-MU-02 | What is uploaded is the monthly / weekly wages file **processed by the bank**, or the bank-processed settlements file | P5 general features | HIGH |
| R-MU-03 | The bank pays, fills the result columns (`[FILE-REJCDE]`, `[RET-CODE]`, `[TRN-REF]`, `[TRN-STATUS]`, `[TRN-DATE]`) and **digitally signs** the output file; the **output** file is the one in the WPS layout (TAB-separated .txt); the bank's input file follows the bank's agreement "with minimum WPS required fields" | P6 §1.6, §1.7 | HIGH (2017 spec; P5 2025 repeats the layout) |
| R-MU-04 | Requirement of the service: bank accounts exist for the establishment and for the workers registered under it | P11 | HIGH |
| R-MU-05 | A Mudad-run payroll or an HR-system upload channel (API) | — | UNVERIFIED (mudad.com.sa returns only a title to our tools) |

**Answer:** No. Mudad does **not** take the file our system writes. It takes the **bank's processed, electronically stamped output**
in the WPS layout. Our §3.1 file has the same layout and tags, with the bank columns left empty. It is a good **bank input** (it
carries the minimum WPS fields, and some banks may accept it as is), but it is never the Mudad upload: it is unsigned and has no
transaction results. **Recommendation:** keep `wps.rs` as the bank-input export (as PR #788 already says in its module docs), and
label it in the UI as "ملف البنك — يُرسل إلى البنك، والبنك يعيد الملف المختوم لرفعه في مدد". Do not build a "Mudad file" export.
Later (a new card): let HR **upload the bank's returned file** back into our system, read `[TRN-STATUS]` per row and record the
payment results (T-0150), which also closes the `[FILE-REF]` loop of QA q788-3. Bank-specific input variants stay with T-0204 slice 2.

---

## 13. T-0244 S5: when may a payroll month be SKIPPED? (third pass, 2026-12-27)

What S5 does (PR #799, `backend/crates/payroll/src/month_order.rs`, read on main `6c5a56e4`): HR may mark a month SKIPPED with
a reason (10–300 characters) while its run is DRAFT or CALCULATED, was never sent, has no entries, and no later run exists. Its
payslips go. Loan installments due that month move one month on. Penalties, custody charges and attendance differences held by the
run are released and wait for the next run. Our system never pays a skipped month's wage later: the next run computes only its
own month.

### الخلاصة بالعربي

- **متى يجوز ألا يكون للشهر مسير؟** إذا لم يستحق أحد أجرًا عن ذلك الشهر: لا موظفين، أو كلهم في إجازة دون أجر طوال الشهر.
  أو إذا دُفع الأجر فعلًا من خارج نظامنا، مثل الأشهر قبل التشغيل، أو التشغيل الموازي مع نظام الموارد البشرية الحالي، أو أشهر
  مستوردة من السجل. أما تخطي شهر فيه أجر مستحق لم يُدفع، لتأجيله أو جمعه مع الشهر التالي، فهو **تأخير للأجر ومخالفة**
  (المواد 90 و61 و94، وغرامة 300 ريال عن كل عامل في جدول المخالفات).
- **الحماية:** نوصي بـ **تنبيه مع سبب** (وهو مطلوب الآن). نضيف إلى التنبيه عدد من لهم أجر مستحق في المسير المحسوب، ونطلب تأكيدًا
  صريحًا بأن أجر هذا الشهر دُفع من خارج النظام. **لا نوصي بالرفض**: حالات ما قبل التشغيل والتشغيل الموازي والاستيراد كلها
  فيها موظفون لهم أيام خدمة مدفوعة.
- **الحسم المضاعف:** لا يلزم أن نؤجل الجزاءات وتكاليف العهدة شهرًا. للحسم حدود شهرية، ومحركنا يطبقها الآن على شهر المسير:
  الغرامات حتى أجر 5 أيام في الشهر (م 70)، وقيمة التالف حتى أجر 5 أيام في كل شهر (م 91)، والقروض حتى 10% (م 92)، والمجموع حتى
  نصف الأجر المستحق (م 93). وما زاد يُرحَّل. الخطر الحقيقي في حالة واحدة: الشهر الذي دُفع خارج النظام ربما حُسمت فيه هذه
  المبالغ هناك، فنحسمها مرة ثانية. والحل أن يرى قسم الموارد البشرية عند التخطي ما سيعود إلى الانتظار، ويعلّم ما سُوّي خارج النظام.

### 13.1 What the texts say

| ID | Finding | Source | Confidence |
|----|---------|--------|------------|
| R-SK-01 | A monthly-paid worker's wage is paid "مرة في الشهر" (once a month), into his account at an approved bank, by the due date. The law sets no day: the contract or the work regulation does (R-WPS-01) | P1 Art. 90(1)(b), 90(2) | HIGH |
| R-SK-02 | The duty is to pay **the wage that is due**. Nothing in the texts read requires a payroll document or a WPS record for a month in which no wage is due | P1 Arts. 90, 94 | HIGH (text); "no zero file needed" MEDIUM (Mudad behaviour, R-SK-07) |
| R-SK-03 | Unpaid leave needs the employer's consent; beyond 20 days the contract is "موقوفًا" (suspended) unless agreed otherwise. Sick leave is unpaid after the first 90 days in the year. Under both, no wage is due for those days | P1 Arts. 116, 117 | HIGH |
| R-SK-04 | An unpaid suspension as a penalty is at most 5 days a month, so it never empties a whole month | P1 Art. 70 | HIGH |
| R-SK-05 | Holding back a wage, or part of it, without a judicial instrument is forbidden. Late payment without "مسوغ مشروع" (a lawful justification) lets the court order payment and a fine of up to double the late wage | P1 Arts. 61(1), 94 | HIGH |
| R-SK-06 | Not paying wages on their due dates, or holding them back without a judicial instrument: 300 SAR per worker, class "serious" | S20 rows 36, 39 (via `saudi-labor-rules.md` R-WPS-09) | HIGH |
| R-SK-07 | Mudad flags each worker registered under the establishment who was not paid ("لم يتم دفع أجر العامل"). The employer justifies it and the worker accepts or rejects. For two reasons from the list, new employee or end of work, Mudad checks GOSI and does not send the justification to the worker. The rest of the list is in a screenshot we could not read | P5 (record alerts; justification rules) | HIGH (rule); **UNVERIFIED** (full list: is "unpaid leave" on it?) |
| R-SK-08 | The compliance rate is workers paid through WPS ÷ workers registered in GOSI. Listed exclusions include workers on leave abroad and new expatriates in their first 90 days. An establishment below the required rate is alerted on day 11 and penalised from day 16 | S19 (R-WPS-05, MEDIUM); P5 (alert days) | MEDIUM |
| R-SK-09 | The employer keeps a **wage record**, paper or electronic: wages, dates received, deductions and the reason for each. The law does not say which software keeps it | P2 Reg. Art. 5(2) | HIGH |
| R-SK-10 | Fines: at most 5 days' wage per offence, and "أكثر من أجر خمسة أيام في الشهر الواحد" may not be deducted for fines. Art. 69 limits when a penalty may be **imposed** (30 days), not when an imposed fine is deducted | P1 Arts. 69, 70 | HIGH (text); "a later month may deduct an earlier fine" MEDIUM-HIGH (no text forbids it) |
| R-SK-11 | Damage to or loss of employer property in the worker's custody: the deduction for it is at most "أجر خمسة أيام في كل شهر"; more needs a claim | P1 Art. 91(1) | HIGH |
| R-SK-12 | Employer loans without consent: what is deducted is at most 10% of his wage. All deductions together are at most half of the wage due, "في جميع الأحوال" (in all cases), unless the labour court allows more | P1 Arts. 92(1), 93 | HIGH |

### 13.2 Answer 1: when is it lawful to have no payroll for a month?

| Case | Lawful? | Why | What Mudad will show |
|------|---------|-----|----------------------|
| (a) Nobody employed that month (before the first hire, or between the last exit and a new hire) | **Yes** | No wage is due (R-SK-02) | Nothing to justify if nobody is registered in GOSI under the establishment (R-SK-08). If a person is still registered after leaving, use the "end of work" reason (R-SK-07) |
| (b) Every employee on unpaid leave (or unpaid sick leave) for the **whole** month | **Yes** | No wage is due for those days (R-SK-03) | "Not paid" for each registered worker, justified by HR; whether an "unpaid leave" reason exists is UNVERIFIED (R-SK-07, lawyer Q46) |
| (c) Month paid outside our system: before go-live, or by the HR system the pilot still runs beside ours | **Yes** | The law asks for the payment and the wage record (R-SK-01, R-SK-09), not for a given software. The wage record of that month lives in the other system | The bank file of the other system was uploaded; nothing from us |
| (d) Import of history (past months entered as records) | **Yes** | Same as (c): the wages were paid. Skipping only says our system will not compute them | Same as (c) |
| (e) A month in which wages were due and **not paid**, skipped to defer or to pay two months together | **No** | A late wage without a lawful justification (R-SK-05, R-SK-06). Our system never pays a skipped month later, so the wage would stay unpaid unless HR pays it outside | "Not paid" per worker, alerts from day 11, penalties from day 16 (R-SK-08) |
| (f) Some employees had paid days (for example joiners late in the month) and the company wants to pay their first days with the next month | **Open** | Art. 90 says once a month but sets no day. Whether paying a first part-month with the next month's wage is late is not answered. A skip is the wrong tool anyway: it drops the whole month for everybody | Lawyer Q47 |

### 13.3 Answer 2: should the system guard the skip?

**Recommendation: "warn and require a reason"** (the reason is already required), with two additions. Do **not** refuse.

- **Why not refuse:** cases (c) and (d) are lawful, and in both active employees had paid service days. For a company that starts
  beside its current HR system, (c) is the normal first months. A refusal would block the pilot.
- **Why not allow silently:** case (e) is a violation per worker (R-SK-05, R-SK-06), and the skip is the only step in our system
  that drops a month's wage for good.
- **Additions (for claude-backend / claude-ux, a hardening item, not a legal blocker):**
  1. The run is calculated before it can be skipped, so the server knows who has a positive wage due. When that count is above 0,
     the dialog shows the count and asks HR to confirm "wages of this month were paid outside this system". The skip request
     carries the confirmation, and the audit event stores it. The 409/400 shape for a missing confirmation follows the module's
     error format.
  2. The dialog says in one line that the skipped month's wage will **not** be added to the next run.
  When the count is 0 (cases a, b), no warning is needed.

### 13.4 Answer 3: double deductions in the next run

**Answer: it is fine within the caps, and the caps are monthly. Penalties and custody charges need not move one month like loans.**

- Each cap is counted on the month of the deduction: fines up to 5 days' wage (R-SK-10), damage up to 5 days' wage (R-SK-11), loans
  up to 10% (R-SK-12), everything up to half the wage due (R-SK-12). The engine already holds them that way in each run, and what does
  not fit carries to the next run (`discipline::payroll::hold_for_run`, `custody::payroll`, `payroll::deduction_limit`, read on main
  `6c5a56e4`). So "two months of penalties in one run" can only mean the next run fills its own monthly room. It never takes two
  months' caps at once. That is lawful.
- Loans are different for a reason of design, not law: the installment plan is a schedule agreed with the worker. Moving it keeps
  that schedule, and the 10% cap would cut a double installment anyway.
- **The real risk is case (c):** in a month paid outside our system, the same fines, custody charges or attendance differences may
  already have been deducted there. Taking them again is a deduction without basis, so it must be refunded, and the court may fine
  up to double (Art. 94). **Recommendation:** when a run with held items is skipped, list those items (count and total per kind) in
  the skip dialog. Before the next run, HR can mark each one "settled outside this system" or cancel it. This is a money-safety
  item for claude-orch to card. It belongs beside the confirmation of 13.3.
- An unpaid **suspension** served in the skipped month belongs to that month. Its days are not wage of the next month. It falls
  under the same "settled outside" step.

### 13.5 Not verified

- The full list of Mudad's "not paid" justification reasons (screenshot in P5, not readable) → Q46.
- Whether GOSI contributions continue during a whole month of unpaid leave (not researched here; GOSI site not readable).
- Paying a late joiner's first part-month with the next month's wage → Q47.
- The regulation text (P2) was read from a copy downloaded on 2026-12-24 from the same URL. The Labor Law (P1) and the Mudad guide
  (P5) were downloaded again and read on 2026-12-27.

---

## 14. u822-21: may HR switch off `eos_applies` on a contract? (fourth pass, 2026-12-27)

The question: PR #822 lets HR untick `eos_applies` on any contract (§7, D5). claude-ux says that for a full-time worker this is void
under Arts. 84 and 8. The texts below come from P1 (Labor Law, Bureau of Experts, read 2026-12-27) and P2 (Reg. Art. 27, the
regulation copy of 2026-12-24).

### الخلاصة بالعربي

- **المكافأة حق نظامي لكل عامل يخضع لنظام العمل** عند انتهاء علاقة العمل بأي سبب، للعقد المحدد المدة وغير المحدد (م 84).
  وشرط إسقاطها في العقد **باطل** (م 8)، إلا ما يكون أكثر فائدة للعامل. والاستثناء الوحيد المسموح بالاتفاق هو إخراج
  العمولات والنسب من أجر الحساب (م 86).
- **لا تُستحق المكافأة نظامًا في حالات محددة:**
  - **حالات تتعلق بنوع العقد:**
    - العمل المرن، بنص اللائحة؛
    - عقد التأهيل والتدريب، ومنه تدريب الطلاب، لأنه ليس عقد عمل؛
    - من استثنتهم المادة 7؛
    - العمل لبعض الوقت، على قراءتنا، وهي سؤال للمحامي.
  - **حالات تتعلق بطريقة الانتهاء، لا بالعقد:**
    - الإنهاء خلال فترة التجربة (م 54)؛
    - الفسخ في حالات المادة 80؛
    - الاستقالة قبل سنتين (م 85).
- **التوصية:** الخادم **يرفض** `eos_applies=false` على عقد دوام كامل (400). على عقد العمل لبعض الوقت يبقى الخيار كما هو. وحالات
  الانتهاء يحسبها محرك نهاية الخدمة من سبب الانتهاء، لا من مفتاح في العقد.

### 14.1 What the texts say

| ID | Finding | Source | Confidence |
|----|---------|--------|------------|
| R-EO-01 | "إذا انتهت علاقة العمل وجب على صاحب العمل أن يدفع" an award: half a month per year for the first five years, a month per year after, on the last wage, pro rata for part years. The article sets no condition on the contract type: it covers fixed-term and open-ended contracts and any way the relationship ends; Arts. 85 and 80 then cut it in named cases | P1 Art. 84 | HIGH |
| R-EO-02 | Every condition against the law is void, and so is every release or settlement of the worker's rights under the law made while the contract runs, "ما لم يكن أكثر فائدة للعامل" (unless more beneficial to the worker). A contract clause "no EOS" for a worker the law covers is therefore void | P1 Art. 8 | HIGH |
| R-EO-03 | The only agreed reduction the law allows, "استثناء من حكم المادة (الثامنة)": the parties may leave commissions, sales percentages and similar variable elements out of the wage the award is computed on | P1 Art. 86 | HIGH |
| R-EO-04 | Renewals of a fixed-term contract extend the original period for rights that depend on length of service | P1 Art. 56 | HIGH |
| R-EO-05 | **Ending by the way the contract ends, not by a contract term.** If the contract ends during probation, "لا يستحق العامل مكافأة نهاية الخدمة عن ذلك" | P1 Art. 54 (M/46 text) | HIGH |
| R-EO-06 | The employer may end the contract without award, notice or compensation only in the cases listed in Art. 80 | P1 Art. 80 | HIGH |
| R-EO-07 | Resignation: one third after 2 to 5 years, two thirds after 5 to 10 years, the full award after 10 years. Nothing before 2 years. Full award when the worker leaves because of force majeure, or for a woman who ends the contract within 6 months of marriage or 3 months of giving birth | P1 Arts. 85, 87 | HIGH |
| R-EO-08 | **Flexible work** (Reg. Art. 27 second): "لا يلزم صاحب العمل تعويض العامل ... بمكافأة نهاية الخدمة" | P2 Reg. Art. 27 second (5) | HIGH |
| R-EO-09 | **Part-time:** the Labor Law reaches part-timers only for safety, occupational health, work injuries "وما يقرره الوزير". The minister's rules list leave, weekly rest, holidays and overtime, not EOS (R-PT-03, R-PT-07, R-PT-12) | P1 Arts. 5(5), 120; P2 Reg. Art. 27 first | MEDIUM (reading from silence; lawyer Q-PT1) |
| R-EO-10 | **Training and qualification contract** (Arts. 45–49) is not a work contract (Art. 50 defines that). Art. 49 applies to it only the rules on annual leave, holidays, maximum hours, rest, safety, work injuries "وما يقرره الوزير", and EOS is not among them. The trainee gets a training allowance ("مكافأة") fixed in the contract. Reg. Art. 16 bis (1) covers training of students and graduates under Art. 47. **A student employed on a normal work contract is a worker like any other**: no text excludes students as such | P1 Arts. 45–50; P2 Reg. Art. 16 bis | HIGH (texts); "student on a work contract has EOS" MEDIUM-HIGH |
| R-EO-11 | Outside the Labor Law altogether (Art. 7, as amended by M/44): family members of the employer working in an establishment that employs nobody else, club and federation players and coaches, domestic workers, agricultural workers and private shepherds, and non-Saudis coming for a set task of at most two months | P1 Art. 7 | HIGH (list); their own regulations not read |

### 14.2 Answers

1. **Does Art. 84 apply to every worker, part-time and fixed-term included?** It covers every worker under the Labor Law, both
   **fixed-term** (expiry is an end of the relationship, R-EO-01, R-EO-04) and open-ended. **Part-time**: the law reaches part-timers
   only as far as the minister decides, and the minister's rules leave EOS out. So, on our reading, Art. 84 does not apply to them
   unless their contract grants it (R-EO-09, MEDIUM, Q-PT1).
2. **Does Art. 8 void a waiver in the contract?** Yes. A clause or release that drops a right the law gives is void while the contract
   runs, unless it is better for the worker (R-EO-02). Only commissions and similar variable elements may be left out of the base
   (R-EO-03).
3. **When does EOS lawfully not apply?**

| Case | EOS? | Where it belongs in our system |
|------|------|--------------------------------|
| Flexible work (Saudis only, Reg. Art. 27 second) | **No**, by text (R-EO-08) | Contract kind FLEXIBLE (not built; D2) |
| Part-time under the part-time rules | **No unless granted**, our reading (R-EO-09) | Contract kind PART_TIME, `eos_applies` default false, HR may switch on (D5) |
| Training / qualification contract, including student training | **No**, it is not a work contract; the training allowance is fixed in the contract (R-EO-10) | A separate contract kind if ever built; not a FULL_TIME contract with the flag off |
| Student on an ordinary work contract (summer or part of the year) | **Yes**, as any worker (full-time), or as a part-timer (R-EO-10) | Normal contract kind |
| Persons outside the Labor Law (Art. 7) | Not under the Labor Law (R-EO-11) | Not a case for this flag; their own regulations apply (not read) |
| Ended during probation | **No** (R-EO-05) | Exit reason, computed by the EOS engine (T-0152), never a contract flag |
| Ended under Art. 80 | **No** (R-EO-06) | Exit reason |
| Resignation before 2 years; a third or two thirds later | **Nothing / part** (R-EO-07) | Exit reason and service length |

4. **What the server should do:** **refuse**, for FULL_TIME only:
   - **FULL_TIME:** `eos_applies=false` → 400 on field `eos_applies`. The error code is the backend's to name, for example
     `EOS_REQUIRED_FULL_TIME`. This holds on create, update and renewal. The UI shows the box ticked and disabled, with one line:
     "مكافأة نهاية الخدمة حق نظامي للعامل بدوام كامل (المادتان 84 و8)". A warning is not enough: the clause is void, so a saved
     `false` could only ever underpay at exit (the worker's claim, and the court's power under Art. 94). Dropping the flag would remove
     the lawful part-time choice.
   - **PART_TIME:** keep the flag. The default stays false and HR may switch it on (D5, until Q-PT1 is answered).
   - **Existing rows:** before the CHECK goes in, any FULL_TIME contract with `false` is set to `true` with an audit entry. The flag is
     not yet read by the EOS calculation (q788-5), so no award changes.
   - A table CHECK `employment_kind <> 'FULL_TIME' OR eos_applies` keeps it true in the database too, as with
     `contracts_part_time_fixed_term`.
   - When FLEXIBLE or a training contract kind is built, `eos_applies` is false and fixed for them by the same CHECK pattern.
     That is a new card, not this fix.
   - Exit-time cases (probation, Art. 80, resignation) stay with the EOS engine and the exit reason. They never come from this flag.

### 14.3 Not verified

- Part-time EOS (Q-PT1, already on the lawyer list).
- The regulations for the Art. 7 groups (not read; not in scope of an HR system for private-sector workers).
- The time limit for an EOS claim: the BOE page marks Chapter 14 (Art. 222) as repealed by decree M/1 of 1435H, so it is not cited.
