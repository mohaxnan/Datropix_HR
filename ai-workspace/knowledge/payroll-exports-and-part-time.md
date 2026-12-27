# Part-time work, payment methods and payroll exports (WPS / Mudad / GOSI)

> **TO BE VERIFIED BY A SAUDI HR/LEGAL EXPERT BEFORE USE IN PRODUCTION.** Research reference, not legal advice.
> Confidence tags as in `saudi-labor-rules.md` §0 (HIGH / MEDIUM / LOW / UNVERIFIED). Quotes are at most 15 words.

| Field | Value |
|-------|-------|
| Card | T-0244 slices S8 + S9 (research part; rows 6 and 7 of the gap table) |
| Author / area owner | claude-research |
| Researched | 2026-12-27 (official texts downloaded and read the same day unless the source table says otherwise) |
| Reads with | `saudi-labor-rules.md` §8 (GOSI) and §9 (WPS), §14 rows 7a–7c; `gov-integrations.md` §2, §3, §8 |
| Code read | main `8070a335`: `backend/crates/payroll/src/wps.rs`, `gosi.rs`, `payments.rs`, `payslips.rs`; `backend/migrations/0008`, `0015`, `0020`, `0056` |

## الخلاصة بالعربي

- **العمل لبعض الوقت** معرّف في المادة 2 من نظام العمل: ساعات أقل من **نصف** ساعات العمل اليومية المعتادة في المنشأة. واللائحة (م 27) تشترط عقدًا **مكتوبًا ومحدد المدة**، وتطبّق عليه أحكام الإجازات والراحة الأسبوعية والعطل والعمل الإضافي، وتلزم بتسجيله في التأمينات **كعامل لبعض الوقت**. مكافأة نهاية الخدمة **غير مذكورة** في ما قرره الوزير، فهي سؤال للمحامي.
- **التأمينات:** لا يوجد ملف شهري رسمي يرفعه صاحب العمل للاشتراكات. التأمينات تحسب من الأجور المسجلة لديها وتصدر **فاتورة**؛ صاحب العمل يحدّث الأجور في بوابتها. الأنفع لنا: كشف **مطابقة** مع الفاتورة، و**قائمة تغيّر الأجور** التي يجب تحديثها في التأمينات.
- **مدد / حماية الأجور:** الملف الذي يُرفع في مدد هو **ملف البنك بعد معالجته وتوقيعه**، فلا نستطيع إنتاج "ملف مدد" بأنفسنا. ما ننتجه هو ملف الرواتب للبنك بالحقول التي تطلبها الوزارة (الأساسي، السكن، الإضافات، الحسومات، رقم الهوية). **ملفنا الحالي `wps.rs` بصيغة الإمارات (EDR/SCR) وليس بالصيغة السعودية**: يجب تصحيحه.
- **طرق الدفع:** الحساب البنكي داخل المملكة، **بطاقة الرواتب**، وحساب في **بنك خارجي** (رمز SWIFT) كلها داخل ملف حماية الأجور. **النقد** خارج النظام ولا يجوز إلا باستثناء من الوزير؛ من يُدفع له نقدًا يظهر في مدد مخالفةً "لم يتم الدفع" ويُبرَّر.
- **مسير تجريبي:** لا يوجد أي قيد نظامي. الشرط الوحيد عندنا: لا يُصدَّر منه ملف بنك.

## Sources

| ID | Source | URL | Accessed |
|----|--------|-----|----------|
| P1 | Labor Law, consolidated text, Bureau of Experts (Arts. 2, 5, 98, 119, 120) | https://laws.boe.gov.sa/BoeLaws/Laws/LawDetails/08381293-6388-48e2-8ad2-a9a700f2aa94/1 | 2026-12-26 (text read again 2026-12-27) |
| P2 | Implementing Regulation of the Labor Law and annexes, HRSD PDF 2025-04: Reg. Art. 27 (part-time and flexible work) and the part-time contract model (pages 95–97) | https://www.hrsd.gov.sa/sites/default/files/2025-04/%D8%A7%D9%84%D9%84%D8%A7%D8%A6%D8%AD%D8%A9%20%D8%A7%D9%84%D8%AA%D9%86%D9%81%D9%8A%D8%B0%D9%8A%D8%A9%20%D9%84%D9%86%D8%B8%D8%A7%D9%85%20%D8%A7%D9%84%D8%B9%D9%85%D9%84%20%D9%88%D9%85%D9%84%D8%AD%D9%82%D8%A7%D8%AA%D9%87%D8%A7.pdf | 2026-12-27 |
| P3 | Social Insurance Law, Royal Decree M/273 of 26/12/1445H, official English translation by the Bureau of Experts (hosted by MISA) | https://misa.gov.sa/app/uploads/2025/07/Social-Insurance-Law.pdf | 2026-12-27 |
| P4 | GOSI awareness platform, employer journey (new law; detailed bill) | https://awareness.gosi.gov.sa/businessJourney.html | 2026-12-27 |
| P5 | HRSD, user guide of the wage protection system on Mudad (PDF, file folder 2025-05; cover says 2023) | https://www.hrsd.gov.sa/sites/default/files/2025-05/dlyl-almstkhdm-mlf-hmayt-alajwr.pdf | 2026-12-27 |
| P6 | HRSD / MoL, "WPS Wages File Specification" (21 pages, folder 2017-06; format agreed with banks 2012) | https://www.hrsd.gov.sa/sites/default/files/2017-06/WPS%20Wages%20File%20Technical%20Specification.pdf | 2026-12-27 |
| P7 | GOSI Online, "Contribution" services page (older portal) | https://www.gosi.gov.sa/GOSIOnline/Contribution_&locale=en_US | 2026-12-27 |
| — | Already in `saudi-labor-rules.md`: S9–S11 (GOSI rates), S13 (Mudad upload service), S19 (WPS program page), S20 (violations schedule 112377) | see that file | 2026-12-07 / 2026-12-17 |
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
| R-GF-07 | **No official monthly contributions upload layout was found.** Contributions follow from the wages registered at GOSI; changes are made per contributor in GOSI's channels (portal, or a GOSI-run integration for HR systems, `gov-integrations.md` §3) | — | absence in P3, P4, P7; GOSI site unreadable | **UNVERIFIED** that no layout exists; MEDIUM that the bill is computed by GOSI |
| R-GF-08 | Contribution base = basic wage; the regulation may add allowances (housing); **minimum** = the minimum set by the competent authority; **maximum 45,000 SAR** | "shall be forty-five thousand riyals (SAR 45,000) per month" | P3 Art. 8(1)–(2) | HIGH (max); minimum still UNVERIFIED (R-GO-07) |
| R-GF-09 | Mudad compares the WPS basic wage with the basic **registered at GOSI** (more than 20% above, or below 50%, is a violation): GOSI wages must be kept current | see R-MD-07 | P5 | HIGH |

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
| R-MD-07 | Checks Mudad runs on a successful file (P5): total ≠ basic + housing + other − deductions → error; deductions **> 50% of total earnings** → alert needing justification; basic **> GOSI basic by 20%** (except workers over 50) → violation; basic **< 50% of GOSI wage** → violation; worker **not registered** under the establishment (GOSI / HRSD) → violation; **not paid** or failed transfer → violation; **paid twice** in a month → alert without justification; more than **30 days** since the last monthly wage → red alert | (tables "تنفيذ لوائح العمل" and "تنبيهات السجلات") | P5 | HIGH (as written in the guide) |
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
| D5 | Part-time EOS | (a) no EOS by default, company may grant it in the contract; (b) full Art. 84 EOS | **(a)**, setting per contract `eos_applies` default **true for FULL_TIME, false for PART_TIME**, HR can switch on; lawyer Q-PT1 | Silence of the minister's list (R-PT-12, MEDIUM). A wrong "no" underpays, so the screen tells HR to confirm with the contract |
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

## 7. Field list for the S8 migration (people) — exact

All money in halalas, civil dates as DATE, account numbers field-encrypted with blind index (ADR-0013), every change audited
(existing employee/contract audit). No new table, so no new RLS policy; the isolation tests of `employees` / `contracts` /
`legal_entities` must cover the new columns.

**`contracts`**

| Column | Type | Rule |
|--------|------|------|
| `employment_kind` | `text NOT NULL DEFAULT 'FULL_TIME'` | `CHECK (employment_kind IN ('FULL_TIME','PART_TIME'))` |
| — | table CHECK | `CHECK (employment_kind <> 'PART_TIME' OR contract_type = 'FIXED')` (R-PT-04) |
| `work_days_per_week` | `smallint NULL` | `CHECK (work_days_per_week BETWEEN 1 AND 7)`; with existing `weekly_hours` gives the daily hours for the D3 warning |
| `eos_applies` | `boolean NOT NULL DEFAULT true` | API default: true for FULL_TIME, false for PART_TIME unless HR sets it (D5) |

**`legal_entities`**

| Column | Type | Rule |
|--------|------|------|
| `usual_daily_hours` | `smallint NOT NULL DEFAULT 8` | `CHECK (usual_daily_hours BETWEEN 1 AND 8)` (Art. 98); the "usual daily hours of the establishment" of R-PT-01 |
| `bank_establishment_id` | `text NULL` | `CHECK (bank_establishment_id ~ '^[0-9A-Za-z]{1,24}$')`; WPS `[ESTB-ID]` (not personal data) |

**`employees`**

| Column | Type | Rule |
|--------|------|------|
| `salary_destination` | `text NOT NULL DEFAULT 'BANK_ACCOUNT_KSA'` | `CHECK IN ('BANK_ACCOUNT_KSA','PAYROLL_CARD','FOREIGN_BANK_ACCOUNT','CASH')`; `CASH` refused by the API while the tenant's cash exemption setting is off (same check as `payments.rs`) |
| `iban_enc`, `iban_bidx` (exist) | — | holds the KSA IBAN or the foreign IBAN; API validates `SA` + 22 for KSA (mod-97), up to 34 for foreign |
| `payroll_card_prn_enc` | `bytea NULL` | `CHECK (octet_length BETWEEN 29 AND 512)`; PRN = 20 digits validated before encryption (R-PM-03) |
| `payroll_card_prn_bidx` | `bytea NULL` | `CHECK (octet_length = 32)`; `num_nulls(enc, bidx) IN (0,2)` |
| `foreign_bank_bic` | `text NULL` | `CHECK (foreign_bank_bic ~ '^[A-Z]{6}[A-Z0-9]{2}([A-Z0-9]{3})?$')` |
| `foreign_bank_name` | `text NULL` | `CHECK (char_length BETWEEN 1 AND 140)` (4*35, R-PM-04 when no BIC) |
| — | table CHECK | `salary_destination <> 'PAYROLL_CARD' OR payroll_card_prn_enc IS NOT NULL` is **not** a DB check (drafts may be incomplete): the run reports `MISSING_ACCOUNT` instead |
| `gosi_prior_periods` | `boolean NULL` | true = contribution periods before 2024-07-03 (old law), false = none (new law), NULL = unknown → derive as today + warning (D13). Saudis only |
| `gosi_registered_wage` | `bigint NULL` | `CHECK (>= 0)`; contributory wage as registered at GOSI, entered by HR (for R-MD-07 and the wage-change list) |
| `gosi_registered_wage_on` | `date NULL` | when it was last confirmed; `num_nulls(gosi_registered_wage, gosi_registered_wage_on) IN (0,2)` |

The last three GOSI columns serve S9; claude-orch may move them into the S9 migration. Summary (S1) gains
`by_employment_kind [{kind, people, net}]` and `by_payment_method` uses the D9 values.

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
Per employee in the file: the R-MD-07 checks that we can compute — deductions > 50% of earnings, basic vs `gosi_registered_wage`
(> +20% unless age > 50 at month end, < −50%), net ≠ split, no file row for an active employee (would show "not paid"), two
payments in the month, more than 30 days since the last paid month. Each with a short reason. No GOSI or Mudad call.

### 8.3 GOSI sheets (Excel via rust_xlsxwriter; right `payroll.run.export`; not an upload file)
- **Contributions of the month** (one row per employee in the run): employee code, name, id number (masked unless the reader has the
  identity right), nationality, regime (`SAUDI_LEGACY` / `SAUDI_NEW` / `NON_SAUDI`, with "derived" mark), employment kind,
  contributory wage used (basic + housing, capped 45,000), annuities employee / employer, SANED employee / employer, hazards employer,
  total employee, total employer; totals row. Used to compare with GOSI's detailed bill (R-GF-05).
- **Changes to make at GOSI** (only rows with something to do): joined this month (no previous run), left this month (service ended),
  contributory wage this month ≠ `gosi_registered_wage` (old, new, difference), part-time registration needed (PART_TIME with no
  confirmation date). One action column in words.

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
