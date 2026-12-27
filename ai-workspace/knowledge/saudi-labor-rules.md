# Saudi labor-law rules for leave, payroll, deductions and end of service

> **TO BE VERIFIED BY A SAUDI HR/LEGAL EXPERT BEFORE USE IN PRODUCTION**
>
> This is a research reference, not legal advice. Every rule carries a source, an access date and a
> confidence tag. Anything marked **UNVERIFIED** must not be coded as fact until an expert confirms it.

| Field | Value |
|-------|-------|
| Card | T-0006 (D0.6) |
| Author | claude-research |
| Researched | 2026-12-07. Deductions, sick leave, payment of wages and the end of a contract read again on 2026-12-17: **section 14** has the answers and what the software must change. Contract end and probation end read again on 2026-12-26 for T-0211 (§7, R-PR-08 to R-PR-12, R-CT-04 to R-CT-10) |
| Law version | Labor Law (نظام العمل), Royal Decree M/51 of 23/8/1426H, as last amended by Royal Decree M/44 of 8/2/1446H, in force from 20/8/1446H (19 Feb 2025). No later amendment appears on the official consolidated text as of 2026-12-07 |
| Regulation version | Implementing Regulation of the Labor Law and its annexes (اللائحة التنفيذية لنظام العمل وملحقاتها), Ministerial Decision 115921 of 19/8/1446H, HRSD file dated 2025-04 |
| Scope | Private-sector employees (Saudi and non-Saudi) of a Saudi employer. Out of scope: domestic workers, flexible work (العمل المرن), part-time details, public sector |

## 0. How to read this file

**Confidence tags**
- **HIGH**: read directly in the official text (law, regulation, GOSI or HRSD publication) on 2026-12-07.
- **MEDIUM**: an official text exists but needs interpretation, or the source is an official statement
  reported by the press, or two official texts are worded differently.
- **LOW**: secondary sources only (law firms, payroll vendors, press).
- **UNVERIFIED**: no reliable source found. Do not code it.

**Conventions used in the worked examples (these are our assumptions, not law):**
- C1. Money in SAR, shown to 2 decimals. Intermediate values are kept unrounded and rounded half-up once at
  the end. (The product stores integer halalas: QUALITY.md §B.)
- C2. "Month = 30 days" comes from the law (Art. 2, HIGH). Daily wage = monthly wage / 30.
- C3. Hourly wage = monthly wage / 30 / 8 (= / 240) for an 8-hour-day schedule. This divisor is
  not in the law, but the ministry's 2025 awareness guide uses it: see `overtime-hourly-wage.md` (MEDIUM).
- C4. Partial years of service are expressed as a fraction (for example 3 years 6 months = 3.5). The
  exact method (days/365, or years + months/12 + days/365) is open question Q8.
- C5. Every example uses invented employees. Holiday dates marked "hypothetical" are invented for the test
  and are not the real calendar.
- C6. "Wage" without a qualifier means the actual wage (الأجر الفعلي), because Art. 2 defines "الأجر" as
  the actual wage.

## Sources

| ID | Source | URL | Accessed |
|----|--------|-----|----------|
| S1 | Labor Law, official consolidated text with amendment history, Bureau of Experts at the Council of Ministers (هيئة الخبراء) | https://laws.boe.gov.sa/BoeLaws/Laws/LawDetails/08381293-6388-48e2-8ad2-a9a700f2aa94/1 | 2026-12-07 |
| S2 | Umm al-Qura gazette: text of the M/44 amendments to the Labor Law | https://www.uqn.gov.sa/details?p=25379 | 2026-12-07 |
| S3 | Umm al-Qura gazette: Cabinet decision approving the M/44 amendments | https://www.uqn.gov.sa/details?p=25377 | 2026-12-07 |
| S4 | HRSD page for the Implementing Regulation and annexes (links to the PDFs below) | https://www.hrsd.gov.sa/knowledge-centre/decisions-and-regulations/regulation-and-procedures/%D8%A7%D9%84%D9%84%D8%A7%D8%A6%D8%AD%D8%A9-%D8%A7%D9%84%D8%AA%D9%86%D9%81%D9%8A%D8%B0%D9%8A%D8%A9-%D9%84%D9%86%D8%B8%D8%A7%D9%85-%D8%A7%D9%84%D8%B9%D9%85%D9%84-%D9%88%D9%85%D9%84%D8%AD%D9%82%D8%A7%D8%AA%D9%87%D8%A7 | 2026-12-07 |
| S5 | Implementing Regulation and annexes, PDF, HRSD (2025-04). Annex 1 = unified Work Regulation model (لائحة تنظيم العمل الموحدة) incl. the violations and penalties schedule (جدول المخالفات والجزاءات); Annex 5 = unified employment contract templates | https://www.hrsd.gov.sa/sites/default/files/2025-04/%D8%A7%D9%84%D9%84%D8%A7%D8%A6%D8%AD%D8%A9%20%D8%A7%D9%84%D8%AA%D9%86%D9%81%D9%8A%D8%B0%D9%8A%D8%A9%20%D9%84%D9%86%D8%B8%D8%A7%D9%85%20%D8%A7%D9%84%D8%B9%D9%85%D9%84%20%D9%88%D9%85%D9%84%D8%AD%D9%82%D8%A7%D8%AA%D9%87%D8%A7.pdf | 2026-12-07 |
| S6 | Ministerial Decision 115921 (19/8/1446H) adopting the regulation, PDF (scanned) | https://www.hrsd.gov.sa/sites/default/files/2025-02/%D9%82%D8%B1%D8%A7%D8%B1%20%D8%A7%D8%B9%D8%AA%D9%85%D8%A7%D8%AF%20%D8%A7%D9%84%D9%84%D8%A7%D8%A6%D8%AD%D8%A9%20%D8%A7%D9%84%D8%AA%D9%86%D9%81%D9%8A%D8%B0%D9%8A%D8%A9%20%D9%84%D9%86%D8%B8%D8%A7%D9%85%20%D8%A7%D9%84%D8%B9%D9%85%D9%84%20%D9%88%D9%85%D9%84%D8%AD%D9%82%D8%A7%D8%AA%D9%87%D8%A7%20%D8%B1%D9%82%D9%85%20115921.pdf | 2026-12-07 |
| S7 | HRSD news: amendments and regulation in force from 20/8/1446H | https://www.hrsd.gov.sa/n/5573537 | 2026-12-07 |
| S8 | HRSD statement on overlapping leaves (weekly rest inside annual leave), as reported by Ajel newspaper, 2021-03-07 | https://ajel.sa/local/cgpq5f | 2026-12-07 |
| S9 | GOSI awareness guide: gradual annuities increase under the new Social Insurance Law 1445H (PDF) | https://awareness.gosi.gov.sa/pdf/Contributions.pdf | 2026-12-07 |
| S10 | GOSI awareness platform, employer journey (new law: rates, contributory wage, maternity compensation) | https://awareness.gosi.gov.sa/businessJourney.html | 2026-12-07 |
| S11 | GOSI awareness platform, journey 1 (rates for people NOT covered by the new law) | https://awareness.gosi.gov.sa/journey1.html | 2026-12-07 |
| S12 | GOSI maternity compensation guide (PDF) | https://awareness.gosi.gov.sa/pdf/MaternityCompensation.pdf | 2026-12-07 |
| S13 | HRSD service page: wage-protection file upload (Mudad) | https://www.hrsd.gov.sa/ministry-services/services/wage-protection-file-upload-service | 2026-12-07 |
| S14 | Okaz newspaper on WPS escalation steps (press, not official text) | https://www.okaz.com.sa/economy/na/2218688 | 2026-12-07 |
| S15 | Labor Law, consolidated text published by HRSD (2025-11, PDF). Names the labor court where S1 still prints the old committee (Arts. 91, 93, 94) | https://www.hrsd.gov.sa/sites/default/files/2025-11/labor-law.pdf | 2026-12-17 |
| S16 | HRSD, deductions from wages and their share (13 Nov 2019) | https://www.hrsd.gov.sa/knowledge-centre/articles/311 | 2026-12-17 |
| S17 | HRSD awareness guide to rights and duties, first issue 2025 (PDF) | https://www.hrsd.gov.sa/sites/default/files/2025-12/dlyl-tw-wy-balhqwq-walwajbat-lashab-al-ml-wal-mal.pdf | 2026-12-17 |
| S18 | User guide of the wage protection system on Mudad, HRSD file 2025-05 (PDF) | https://www.hrsd.gov.sa/sites/default/files/2025-05/dlyl-almstkhdm-mlf-hmayt-alajwr.pdf | 2026-12-17 |
| S19 | HRSD page of the wage protection program (undated; older than S18) | https://www.hrsd.gov.sa/knowledge-centre/initiatives/national-transformation-initiatives-bank/108808 | 2026-12-17 |
| S20 | Schedule of violations and penalties of employers, Ministerial Decision 112377 of 21/8/1447H (9 Feb 2026), PDF (scan, page 5 read by eye) | https://www.hrsd.gov.sa/sites/default/files/2026-02/qrar-wzary---112377.pdf | 2026-12-17 |
| S21 | HRSD news of 6 Oct 2025: the wage clause of a documented contract can be enforced directly | https://www.hrsd.gov.sa/media-center/news/%D8%A8%D9%86%D8%AF-%D8%A7%D9%84%D8%A3%D8%AC%D8%B1-%D9%81%D9%8A-%D8%B9%D9%82%D8%AF-%D8%A7%D9%84%D8%B9%D9%85%D9%84-%D8%A7%D9%84%D9%85%D9%88%D8%AB%D9%82-%D8%B3%D9%86%D8%AF%D9%8B%D8%A7-%D8%AA%D9%86%D9%81%D9%8A%D8%B0%D9%8A%D9%8B%D8%A7-%D9%84%D8%AA%D8%B3%D8%B1%D9%8A%D8%B9-%D8%A7%D9%84%D9%81%D8%B5%D9%84-%D9%81%D9%8A-%D8%A7%D9%84%D9%85%D9%86%D8%A7%D8%B2%D8%B9%D8%A7%D8%AA-%D8%A7%D9%84%D8%B9%D9%85%D8%A7%D9%84%D9%8A%D8%A9 | 2026-12-17 |
| S22 | Civil Transactions Law, Royal Decree M/191 of 29/11/1444H, Bureau of Experts | https://laws.boe.gov.sa/BoeLaws/Laws/LawDetails/655fdb42-8c96-422b-b8c4-b04f0095c94c/1 | 2026-12-17 |
| S23 | Law of Evidence, Umm al-Qura gazette | https://www.uqn.gov.sa/details?p=18818 | 2026-12-17 |

Notes on the sources:
- S1 shows, for each article, the amendment history and then the original 1426H text. The **current**
  text is the latest amendment shown (M/44 where present, otherwise M/46 of 1436H, otherwise the original).
  This was checked article by article.
- M/44 (S2) amended Arts. 2, 7, 22, 30, 35, 37, 39, 40, 42–44, 46–48, 51–53, 61, 72, 74, 75, 79 bis
  (new), 107(1), 113, 151, 168, 178, 182, 196, 198, 199, 209, 229 bis, 230 and repealed some
  enforcement articles. **It did not change** Arts. 77, 80, 81, 84–88, 90–93, 98, 104, 109–111, 114–117.
- The official GOSI website pages (gosi.gov.sa) render by JavaScript and could not be read by our tools.
  GOSI facts come from GOSI's own awareness platform (S9–S12), which is an official GOSI domain.

---

## 1. Working hours, weekly rest, Ramadan, overtime

| ID | Rule | Article | Source | Confidence |
|----|------|---------|--------|------------|
| R-WH-01 | Maximum actual work (التشغيل الفعلي): 8 hours per day if the employer uses the daily standard, or 48 hours per week if it uses the weekly standard | Art. 98 | S1 | HIGH |
| R-WH-02 | **Ramadan, Muslims only**: actual hours reduced to at most 6 per day or 36 per week. Non-Muslims keep normal hours. *Product note: the engine must apply this without a religion field — per-employee "Ramadan reduced hours applies" schedule flag set by HR, see pdpl-checklist.md §7.1* | Art. 98 | S1 | HIGH |
| R-WH-03 | The minister may raise hours to 9/day for some categories or cut them to 7/day for hazardous work | Art. 99 | S1 | HIGH |
| R-WH-04 | Shift (rotation) work may exceed 8/48 with ministry approval if the average over 3 weeks or less stays within 8/day or 48/week | Art. 100 | S1 | HIGH |
| R-WH-05 | No more than 5 consecutive hours without a break of at least 30 minutes for rest, prayer and food; no more than **12 hours** at the workplace per day (M/46 text) | Art. 101 | S1 | HIGH |
| R-WH-06 | Breaks are not working time | Art. 102 | S1 | HIGH |
| R-WH-07 | Weekly rest (الراحة الأسبوعية): **Friday** by default; the employer may substitute another day for some workers after notifying the labor office; at least 24 consecutive hours, fully paid; **may not be replaced by cash** | Art. 104 | S1 | HIGH |
| R-WH-08 | The law requires **one** weekly rest day. A second rest day (e.g., Fri + Sat) is a contract/company choice, recorded in the contract (Annex 5 clause 7) | Art. 104; S5 Annex 5 cl. 7 | S1, S5 | HIGH |
| R-WH-09 | Exceptions (inventory, preventing accidents, abnormal work pressure, seasons): still capped at **10 hours/day or 60 hours/week**. Annual overtime cap **720 hours**; more only with the worker's consent | Art. 106; Reg. Art. 22 | S1, S5 | HIGH |
| R-WH-10 | Exempt from Arts. 98/101: senior managers with employer authority; preparatory/complementary work (max 30 min/day added: 15 + 15); intermittent work (10 h/day, 8 h in Ramadan; 48 h/week, 36 h in Ramadan for Muslims); guards and cleaners (12 h/day, 10 h in Ramadan; 48/36 per week) | Art. 108; Reg. Art. 23 | S1, S5 | HIGH |
| R-OT-01 | **Overtime rate** (amended by M/44): hourly wage **plus 50% of the basic wage** (أجر الساعة مضافاً إليه 50% من أجره الأساسي) | Art. 107(1) | S1, S2 | HIGH |
| R-OT-02 | **"Hourly wage" base**: the law does not define it. The official unified contract template (Annex 5, clause 11.4) says the overtime pay equals the hourly rate of the **total wage (الأجر الإجمالي)** plus 50% of the **basic hourly wage**. So: OT hour = (total monthly wage / divisor) + 0.5 × (basic monthly wage / divisor) | Art. 107(1); Annex 5 cl. 11.4 | S5 | MEDIUM (divisor from the ministry's guide, not the law: C3, `overtime-hourly-wage.md`) |
| R-OT-03 | Weekly standard: hours above the weekly standard are overtime | Art. 107(2) | S1 | HIGH |
| R-OT-04 | **All hours worked on holidays and Eids (أيام العطل والأعياد) are overtime** | Art. 107(3) | S1 | HIGH |
| R-OT-05 | **Compensatory leave instead of OT pay** (new in 2025): only with the worker's consent; at least **1.5 hours of leave per OT hour**; the employer may schedule it within **60 days** of the OT work unless agreed otherwise; at most **30 days** of compensatory leave per year; unused compensatory leave is **paid on exit** | Art. 107(1); Reg. Art. 22 bis | S1, S5 | HIGH |
| R-OT-06 | Overtime requires a written or electronic assignment stating hours and days (model Work Regulation Art. 29) | Annex 1 Art. 29 | S5 | HIGH |

**Worked examples (test cases)**

| Test ID | Inputs | Expected output |
|---------|--------|-----------------|
| TC-OT-01 | Basic 6,000; housing 1,500; transport 500 (total 8,000). Daily-standard schedule 8 h. 10 OT hours on normal workdays | Hourly total = 8,000/240 = 33.3333; 50% basic hourly = 0.5 × 6,000/240 = 12.50; OT hour = 45.8333; **OT pay = 458.33** |
| TC-OT-02 | Same wage. Ramadan. (a) Muslim worker, scheduled 6 h, works 8 h on one workday. (b) Non-Muslim worker, scheduled 8 h, works 8 h | (a) 2 OT hours → **91.67**. (b) 0 OT hours → **0.00**. (Which divisor applies in Ramadan: Q4) |
| TC-OT-03 | Same wage. Works 5 hours on National Day (official holiday) | All 5 hours are OT (R-OT-04) → **229.17**, on top of the normal monthly wage that already pays the holiday |
| TC-OT-04 | 12 OT hours; worker consents in writing to compensatory leave | Minimum compensatory leave = **18 hours**; must be scheduled within 60 days unless agreed; if the worker leaves before using it, it is paid |
| TC-OT-05 | Worker already has 700 OT hours this year; manager assigns 30 more | Total 730 > 720 → **block unless the worker's consent is recorded** (Reg. Art. 22) |

---

## 2. Wage definitions: which wage for which calculation

| ID | Rule | Article | Source | Confidence |
|----|------|---------|--------|------------|
| R-WG-01 | **Basic wage (الأجر الأساسي)**: everything paid for the work under the contract, whatever its type, **plus periodic raises (العلاوات الدورية)** | Art. 2 | S1 | HIGH |
| R-WG-02 | **Actual wage (الأجر الفعلي)**: basic wage plus all other increments due for effort, risk, or under the contract or work regulation. Examples listed: commissions and percentages of sales/profits; allowances for effort or risk; cost-of-living or family increments; grants/bonuses that are contractual or customary; **in-kind benefits (الميزات العينية)**, valued at a maximum of **2 months' basic wage per year** unless the contract values them higher | Art. 2 | S1 | HIGH |
| R-WG-03 | **"Wage" (الأجر) used alone in the law means the actual wage** | Art. 2 | S1 | HIGH |
| R-WG-04 | Housing and transport allowances are not named in the Art. 2 list, but the list is open ("ومن ذلك") and the employer must provide housing and transport or pay a cash allowance **with the wage** (Art. 61(5)–(6), added by M/44). Treat them as part of the actual wage | Arts. 2, 61 | S1, S2 | MEDIUM-HIGH |
| R-WG-05 | **Month = 30 days** unless the contract or work regulation says otherwise | Art. 2 | S1 | HIGH |
| R-WG-06 | Commissions and sales percentages may be **excluded from the EOS wage by agreement** | Art. 86 | S1 | HIGH |
| R-WG-07 | Piece-rate / production pay: use the average wage of actual working days in the **last year of service** for any statutory entitlement; commission-only pay: average daily wage over actual working days | Art. 96 | S1 | HIGH |
| R-WG-08 | Net wage (صافي الأجر) in the unified contract = basic + all allowances in clause 9.1.1, minus the employee GOSI share; excludes in-kind wages and commissions | Annex 5, definitions | S5 | HIGH |

**Which base for which calculation**

| Calculation | Base | Basis | Confidence |
|-------------|------|-------|------------|
| Overtime | Total-wage hourly rate + 50% of basic hourly rate | R-OT-01/02 | MEDIUM |
| Annual leave pay and leave encashment | Actual wage / 30 per day | Arts. 2, 109, 111 | HIGH (base) |
| Sick leave pay (100% / 75%) | Actual wage | Arts. 2, 117 | MEDIUM-HIGH |
| End-of-service award | **Last** actual wage (الأجر الأخير); commissions excludable by agreement | Arts. 2, 84, 86 | HIGH |
| Notice pay in lieu (Art. 76) | Worker's wage for the notice period | Art. 76 | HIGH |
| Art. 77 compensation | Wage (actual) | Arts. 2, 77 | MEDIUM-HIGH |
| Absence: wage for absent days | Actual wage / 30 | Annex 1 schedule ("deduct the wage of the absence period"), Art. 2 | MEDIUM |
| Penalty fines (% of daily wage, days' wage); five days' wage for damage | "Daily wage" / "wage of N days": actual wage, because Art. 2 defines "wage" so; neither article says "basic" | Arts. 2, 70, 91; Annex 1 | MEDIUM-HIGH (Q11) |
| Loan recovery cap 10% | "His wage" (من أجره): actual wage. The word "due" is not there | Arts. 2, 92(1) | MEDIUM (Q24) |
| Court debts 1/4; overall 50% cap | "The wage due" (الأجر المستحق): actual wage due | Arts. 92(6), 93 | MEDIUM-HIGH |
| GOSI contributions | Basic (+ commissions) + housing (cash, or in-kind valued at 2 months' basic); max 45,000/month | GOSI law, S10 | HIGH (Saudi, new law); MEDIUM (old law) |

| Test ID | Inputs | Expected output |
|---------|--------|-----------------|
| TC-WG-01 | Basic 5,000; housing cash 1,250; transport 500; food allowance 300; no commission | Actual wage = **7,050.00**; daily = **235.00**; GOSI contributory wage = **6,250.00** |
| TC-WG-02 | Basic 4,000; housing provided in kind (company accommodation), no cash housing | GOSI contributory wage = 4,000 + 4,000 × 2/12 = **4,666.67** (MEDIUM: we read "2 months' basic" as a yearly value; Q14). Actual wage for EOS includes the in-kind value, max 2 months' basic per year (R-WG-02) |
| TC-WG-03 | Basic 3,000 + monthly sales commission (last 12 months average 1,200); contract excludes commission from EOS | EOS wage = basic + fixed allowances only, commission excluded (Art. 86) |

---

## 3. Annual leave

| ID | Rule | Article | Source | Confidence |
|----|------|---------|--------|------------|
| R-AL-01 | Entitlement: **at least 21 days** per year, raised to **at least 30 days** once the worker has completed **5 continuous years** with the employer. Paid **in advance** | Art. 109(1) | S1 | HIGH |
| R-AL-02 | The leave must be taken in its year; the worker cannot waive it or take cash instead **during service**. The employer sets the dates by work needs and must notify the worker **at least 30 days** before | Art. 109(2) | S1 | HIGH |
| R-AL-03 | **Carry-over**: the worker may, with employer consent, postpone the leave or part of it to the next year. The employer may postpone it after the entitlement year by up to **90 days**; further postponement needs the worker's **written** consent and may not go beyond the **end of the following year** | Art. 110 | S1 | HIGH |
| R-AL-04 | **Cash-out on exit**: the worker is paid for entitled days not taken, **and** for the part-year in proportion to time served | Art. 111 | S1 | HIGH |
| R-AL-05 | With the employer's approval, a worker may take part of the leave in proportion to the part of the year served; the contract may grant more than the minimum | Annex 1 Art. 33 | S5 | HIGH |
| R-AL-06 | **Official holidays inside annual leave** (both Eids, National Day, Founding Day): the annual leave is **extended** by those days | Reg. Art. 24(2)(2); Annex 1 Art. 39 | S5 | HIGH |
| R-AL-07 | **Sick leave inside annual leave**: annual leave is **suspended** for the sick days and resumes afterwards | Reg. Art. 26; Annex 1 Art. 41 | S5 | HIGH |
| R-AL-08 | The worker may join annual leave to sick leave | Art. 82; Annex 1 Art. 41 | S1, S5 | HIGH |

### R-AL-09: calendar days or working days? (explicit answer)

**Answer: by default, annual leave is counted in calendar days, with official holidays excluded (the leave is
extended by them). A contract may instead define annual-leave days as working days. The product must
therefore support both, as a per-contract setting, with calendar days as the default.**

The legal basis, in order:

1. **The law says "days", not working days.** Art. 109 says "واحد وعشرين يومًا" / "ثلاثين يومًا". It never
   says working days (أيام عمل). (S1, HIGH)
2. **The regulation carves out official holidays only.** Reg. Art. 24 says that if official holidays
   overlap annual leave, the annual leave is extended by those days. It gives no such rule for weekly rest
   days inside annual leave. For sick leave, Reg. Art. 26 says weekly rest days inside sick leave are not
   compensated. (S5, HIGH)
3. **HRSD's own statement (2021):** weekly rest days that fall inside annual leave count as annual-leave
   days, and the worker gets no extra days for them, unless the contract or the company's work regulation
   says otherwise; official holidays extend the leave. (S8, MEDIUM: an official statement, but as reported
   by the press in 2021, before the 2025 amendments)
4. **The official unified employment contract template (Annex 5 of the 2025 regulation, S5) shows the
   choice.** Its English text of clause 8.1 says the leave is "(N) calendar days" per year and defines
   "day" as a calendar day. Its **Arabic** definition of "day" reads: "يقصد بكلمة يوم الواردة في هذا العقد
   يوم تقويمي باستثناء بند الإجازات السنوية فقرة (1.8) فيقصد بها يوم عمل" (calendar day, except annual
   leave clause 8.1, where it means a working day), with the note "تظهر العبارة المحددة باللون الأحمر
   كخيار عند إنشاء العقد" (the phrase marked in red appears as an option when the contract is created).
   We read this as: Qiwa offers the working-day definition as an **option** when the contract is created.
   (S5, MEDIUM: the PDF text was extracted without colors, so we could not see which words are red; the
   English and Arabic sides differ.)
5. **More favorable terms are allowed.** A working-day definition gives the worker more leave than the
   minimum, which the contract may do (Art. 109 sets a minimum; Annex 1 Art. 33).

Consequences for implementation:
- Default count = every calendar day from the first leave day to the last, **minus** official holidays
  (Reg. Art. 24), with sick days suspending the leave (Reg. Art. 26).
- Weekly rest days that fall **inside** the leave are counted as leave days. Rest days immediately before
  the first leave day or after the last leave day are **not** counted (the leave starts on the first
  requested day and ends on the last requested day) (S8, MEDIUM).
- If the employee's contract defines annual-leave days as working days, count only scheduled working days
  (still excluding official holidays).
- **Comparison with the incumbent system**: it counts calendar days by default, which matches the legal
  default. Whether it also extends leave for official holidays and suspends it for sick leave is
  **unknown**. Implement both rules; do not copy blindly.

### Accrual

| ID | Rule | Confidence |
|----|------|------------|
| R-AL-10 | Pro-rata accrual for part-years is required by Art. 111 ("بنسبة ما قضاه منها في العمل"). The law gives no daily formula. Examples use entitlement × days served / 365 | MEDIUM (formula is practice; Q7) |
| R-AL-11 | The 30-day rate applies once 5 continuous years are completed (Art. 109). Whether it applies from that date or from the next leave year is not stated | MEDIUM (Q6) |
| R-AL-12 | Unpaid leave above 20 days suspends the contract, and "all effects" of the contract stop for the suspended period unless agreed otherwise (Reg. Art. 25) → no annual-leave accrual for the suspended days | MEDIUM |

| Test ID | Inputs | Expected output |
|---------|--------|-----------------|
| TC-AL-01 | Calendar default. 3 years' service (21 days/yr). Weekly rest Fri + Sat. Leave of 21 days requested from Mon 2026-06-01. No official holiday in the period | Last leave day **Sun 2026-06-21**; return **Mon 2026-06-22**; balance −**21** (the 3 Fridays and 3 Saturdays inside count as leave) |
| TC-AL-02 | Same, but a hypothetical 4-day official holiday falls on 2026-06-10 to 2026-06-13, inside the leave | Leave extended by 4 → last day **Thu 2026-06-25**; balance −**21** (not −25) |
| TC-AL-03 | Calendar default, Sun–Thu workweek. Leave requested Sun 2026-08-02 to Thu 2026-08-06 | Balance −**5**. Fri 08-07 and Sat 08-08 after the leave are not counted |
| TC-AL-04 | Contract defines annual-leave days as working days. Sun–Thu workweek. 21 days from Mon 2026-06-01, no holidays | Last leave day **Mon 2026-06-29**; return Tue 2026-06-30; balance −21 working days (29 calendar days) |
| TC-AL-05 | Hire date 2021-03-01, continuous service | From 2026-03-01 (5 years completed) the entitlement becomes **30** days/year (timing rule: Q6) |
| TC-AL-06 | Exit. Actual wage 9,000 (daily 300). Entitlement 30/yr. Untaken carried days 10. 146 days served in the current leave year, nothing taken | Current-year accrual = 30 × 146/365 = 12.00; total 22 days → **6,600.00** |
| TC-AL-07 | Leave year ended 2025-12-31 with 8 days untaken; employer postpones | Employer alone: until **2026-03-31** (90 days). Beyond that only with the worker's written consent, and no later than **2026-12-31** |
| TC-AL-08 | Worker on annual leave of 21 days from Mon 2026-06-01; certified sick 2026-06-05 to 2026-06-09 (5 days) | Annual leave suspended for 5 days; 5 days count against sick-leave tiers; annual leave resumes and ends **Fri 2026-06-26**; annual balance −21 |

---

## 4. Sick leave and other leave types

### Sick leave

| ID | Rule | Article | Source | Confidence |
|----|------|---------|--------|------------|
| R-SL-01 | Worker with proven illness: **first 30 days full wage, next 60 days at 3/4 wage, next 30 days unpaid**, within one year, continuous or intermittent | Art. 117 | S1 | HIGH |
| R-SL-02 | "One year" = **the year that starts on the date of the first sick leave** (a cycle per employee, not the calendar year and **not the 365 days before each leave**). That the next cycle starts with the first sick leave after the old one ended is our reading (Q31) | Art. 117 | S1 | HIGH; next cycle MEDIUM |
| R-SL-03 | Proof: the right belongs to the worker "who proves his illness" (Art. 117), by a certificate from the company doctor or an approved medical body (Annex 1 Art. 41). **No text gives a number of days that need no certificate** | Art. 117; Annex 1 Art. 41 | S1, S5 | HIGH |
| R-SL-04 | Weekly rest days inside sick leave are **not** compensated. That they take a place in the 30 / 60 / 30 days follows from "days" in Art. 117, but is not said (Q31) | Reg. Art. 26; Annex 1 Art. 41 | S5 | HIGH; counting MEDIUM |
| R-SL-05 | Official holidays inside sick leave are paid at **full wage**, whatever the sick-leave tier | Reg. Art. 24(2)(3) | S5 | HIGH |
| R-SL-06 | The employer may not end the contract for illness before the sick-leave periods are exhausted | Art. 82 | S1 | HIGH |
| R-SL-07 | Kidney-dialysis day: paid leave on each dialysis day, with a medical report | Annex 1 Art. 42 | S5 | HIGH |
| R-SL-08 | Sick leave does not count toward the probation period | Art. 53; Reg. Art. 19 | S1, S5 | HIGH |
| R-SL-09 | Work injuries are covered by the GOSI occupational-hazards branch, not by Art. 117 | GOSI | — | UNVERIFIED in detail (out of scope) |

| Test ID | Inputs | Expected output |
|---------|--------|-----------------|
| TC-SL-01 | Actual wage 6,000 (daily 200). Cycle starts 2026-01-10 (first sick day). 40 sick days in the cycle | Days 1–30 full; days 31–40 at 75% → reduction 10 × 50 = **500.00** |
| TC-SL-02 | Same wage, 100 sick days in the cycle | 30 full; 60 at 75% (reduction 3,000); 10 unpaid (reduction 2,000) → total reduction **5,000.00** |
| TC-SL-03 | Cycle started 2026-01-10. Next sick leave starts 2027-01-12 | Cycle 1 covered 2026-01-10 to 2027-01-09; **new cycle** starts 2027-01-12 with full-pay tier reset |
| TC-SL-04 | Worker in the 75% tier; a hypothetical 1-day official holiday falls inside the sick period | Holiday day paid at **100%** (Reg. Art. 24) |
| TC-SL-05 | Same wage. Sick 2026-01-10 to 01-19 (10 days), 2026-11-01 to 12-10 (40 days), 2027-01-12 to 01-21 (10 days) | Cycle 1 (to 2027-01-09): days 1–30 full, days 31–50 at 75% → reduction 20 × 50 = **1,000.00**. The January 2027 leave opens cycle 2: **full pay, reduction 0.00** (365 days looking back would wrongly take 500.00) |

### Maternity, paternity, marriage, bereavement, Iddah, Hajj, exam, unpaid

| ID | Rule | Article | Source | Confidence |
|----|------|---------|--------|------------|
| R-ML-01 | **Maternity (إجازة الوضع), from 19 Feb 2025: 12 weeks at full wage.** The 6 weeks after delivery are mandatory; the other 6 weeks she distributes as she wishes, starting at the earliest **4 weeks before** the expected delivery date (medical certificate) | Art. 151(1) (M/44) | S1, S2 | HIGH |
| R-ML-02 | If delivery is later than expected and the remaining leave falls below 6 weeks, the missing days are **unpaid** leave. She may extend by **one month unpaid** in all cases | Art. 151(1) | S1 | HIGH |
| R-ML-03 | Sick or disabled newborn needing constant care: **+1 month full pay** after maternity leave, extendable **+1 month unpaid** | Art. 151(2) | S1 | HIGH |
| R-ML-04 | No dismissal or dismissal warning during pregnancy or maternity leave, including certified illness from either, up to 180 days a year | Art. 155 | S1 | HIGH |
| R-ML-05 | Nursing breaks up to 1 hour/day after return, counted as working time, no pay cut | Art. 154 | S1 | HIGH |
| R-ML-06 | **GOSI maternity compensation (from births in July 2025):** GOSI pays, "on behalf of the employer", 100% of the average contributory wage of the 12 months before birth, for **3 months** (+1 month for a sick/disabled child). Conditions: the woman is in the occupational-hazards branch (Saudi or non-Saudi), on the job at birth, with at least 12 months of contributions in the 36 months before birth. **It cannot be combined with the wage** | GOSI rules | S10, S12 | HIGH (that it exists); open on payroll interaction (Q15) |
| R-PL-01 | **Paternity: 3 days** full pay, to be taken within **7 days** of the birth | Art. 113 (M/44) | S1, S2 | HIGH |
| R-OL-01 | **Marriage: 5 days** full pay | Art. 113 | S1 | HIGH |
| R-OL-02 | **Death of spouse, ascendant or descendant: 5 days**; **death of brother or sister: 3 days** (new in 2025); full pay. All counted **from the date of the event** | Art. 113 | S1 | HIGH |
| R-OL-03 | Employer may request supporting documents for Art. 113 leaves | Art. 113 | S1 | HIGH |
| R-OL-04 | **Iddah (إجازة عدة)**: Muslim female worker whose husband dies: at least **4 months and 10 days** full pay from the death; extendable unpaid if pregnant until delivery. Non-Muslim: **15 days** full pay. *Product note: no religion field — HR chooses the statutory duration per leave request, see pdpl-checklist.md §7.1* | Art. 160 | S1 | HIGH |
| R-OL-05 | **Hajj: 10 to 15 days** paid, **including** the Eid al-Adha holiday; once during service, only if not performed before; requires **2 continuous years** of service; employer may limit the number of workers per year | Art. 114 | S1 | HIGH |
| R-OL-06 | **Exam leave**: if the employer approved enrollment: full pay for the actual exam days of a non-repeated year; unpaid for a repeated year; pay forfeited if the worker did not sit the exam. Without employer approval: exam days taken from annual leave if available, else unpaid. Request at least **15 days** before | Art. 115 | S1 | HIGH |
| R-UL-01 | **Unpaid leave**: by agreement, for an agreed period. The contract is **suspended for the part above 20 days** unless agreed otherwise | Art. 116 | S1 | HIGH |
| R-UL-02 | While suspended, **all effects of the contract stop** unless agreed otherwise; a fixed-term contract is extended by the suspension period | Reg. Art. 25 | S5 | HIGH |
| R-UL-03 | "Continuous service" (الخدمة المستمرة) still counts as continuous through statutory leaves and holidays, exam absences, and unpaid absences not exceeding **20 days, intermittent, per work year** | Art. 2 | S1 | HIGH |
| R-UL-04 | Effect on EOS service and leave accrual: suspended days (above 20) are **excluded** from service duration and from annual-leave accrual, unless agreed otherwise | Art. 116 + Reg. Art. 25 | S1, S5 | MEDIUM (inference from "all effects stop"; Q9) |
| R-OL-07 | Working for another employer during any leave: the employer may withhold or recover that leave's pay | Arts. 118, 157 | S1 | HIGH |

| Test ID | Inputs | Expected output |
|---------|--------|-----------------|
| TC-ML-01 | Expected delivery date E. Leave starts E−28 days. Birth at E+10 | Pre-birth days used = 38; paid days left = 84 − 38 = 46 ≥ 42 → no unpaid top-up |
| TC-ML-02 | Leave starts E−28. Birth at E+21 | Pre-birth days = 49; paid days left = 35 < 42 → **7 unpaid days** to complete the mandatory 6 weeks |
| TC-ML-03 | Eligible employee, birth in 2026, average contributory wage (12 months) 6,500 | GOSI pays **19,500.00** (3 × 6,500). Employer pays no wage for the same period (no combining). Treatment of the gap to the actual wage: Q15 |
| TC-OL-01 | Hajj request; service 1 year 11 months | **Rejected** (needs 2 continuous years) |
| TC-OL-02 | Brother dies on Tue 2026-09-01 | 3 paid days counted from the event: 09-01 to 09-03 |
| TC-UL-01 | Hire 2020-01-01; termination effective 2026-01-01 (6.0 years); one agreed unpaid leave of 50 days in 2023; nothing agreed about suspension effects; last actual wage 10,000; employer-side termination | Suspended days = 50 − 20 = 30; service = 6 − 30/365 = 5.91781 years; EOS = 0.5 × 10,000 × 5 + 10,000 × 0.91781 = **34,178.08** (MEDIUM; Q9) |

---

## 5. Absence deductions, deductions caps, penalties and procedure

### Deductions (الحسم من الأجر)

| ID | Rule | Article | Source | Confidence |
|----|------|---------|--------|------------|
| R-DD-01 | No deduction for private claims without the worker's **written** consent, except: (1) employer loans, if **what is deducted from the worker for them** is at most **10% of his wage** (all his loans together, not each one); (2) social insurance and other statutory contributions; (3) savings fund and its loans; (4) employer housing-ownership schemes "or any other benefit"; (5) **fines for violations and the amount for damaged property**; (6) court-ordered debts, **max 1/4 of the wage due** per month unless the judgment says otherwise (maintenance debts first) | Art. 92 | S1, S15, S16 | HIGH (text); "all loans together" MEDIUM-HIGH |
| R-DD-02 | **Overall cap: "in all cases" deductions may never exceed half (50%) of the wage due**, unless the labor court allows more. Consent is not named as an exception. If the court finds the worker needs more than half, he is given **no more than 3/4** of his wage. Everything on the Art. 92 list counts, social insurance included (our reading) | Art. 93 | S1, S15, S16 | HIGH; what counts MEDIUM-HIGH |
| R-DD-03 | Loss of or damage to employer property by the worker's fault: deduct what the repair needs, **max 5 days' wage per month "for this purpose"**. **Grievance: either side, before the labor court, within 15 working days, or the right lapses**; for the worker from the day the employer told him, for the employer (who wants more) from the discovery. If the court decides for the worker, the money goes back within 7 days. "Working day" is not defined | Art. 91 | S1, S15 | HIGH |
| R-DD-04 | Unlawful deduction or late wages: court may order repayment and fine the employer up to **double** the amount | Art. 94 | S1 | HIGH |
| R-DD-05 | **Wage for unexcused absence**: the penalty schedule (Annex 1) adds "in addition to deducting the wage of the absence period" to the continuous-absence rows 12–14 (not to row 11, one day). There is no separate article that sets the formula; daily wage = actual wage / 30 (C2) | Annex 1 schedule; Art. 2 | S5 | MEDIUM |
| R-DD-06 | Whether the unpaid absence wage counts toward the Art. 93 50% cap (it is arguably non-payment, not a deduction) is not stated. The penalty schedule calls it a deduction ("حسم أجر مدة الغياب"), and the wage protection system flags any record with more than 50% in its deductions column | Annex 1; S18 | S5, S18 | Q10 |
| R-DD-07 | **Two monthly limits of 5 days**: fines (Art. 70: "وفاءً للغرامات") and damage (Art. 91: "لهذا الغرض") each name their own purpose. No text adds them up; both stay inside the half of Art. 93 | Arts. 70, 91, 93 | S1 | MEDIUM-HIGH (Q23) |
| R-DD-08 | **Grievance inside the company**: the model Work Regulation gives the worker 30 days (without official holidays) against any act, measure or penalty, an answer within 15 days, then 30 days for the court. Whether it stops the 15 working days of Art. 91 is not said | Annex 1 Art. 71 | S5 | HIGH (text); relation UNVERIFIED (Q23) |
| R-DD-09 | **Wage paid by mistake**: the receiver must give it back, unless the payer knew that it was not owed (S22 Art. 145). The Labor Law has no rule for taking it from a later wage, and it is not on the Art. 92 list, so **written consent** is needed as the text reads; Art. 94 punishes a deduction without it. At the end of service the employer may deduct "any debt due to him because of the work" (Art. 88) | Arts. 88, 92, 94; S22 Arts. 145, 281 | S1, S22 | MEDIUM-HIGH (Q26) |
| R-DD-10 | Written consent for more than 10% for a loan: not answered. Art. 92 reads as if the 10% belongs to deductions **without** consent; Art. 8 voids any condition against the law and any waiver during the contract unless it is better for the worker | Arts. 8, 92 | S1 | UNVERIFIED (Q24) |
| R-DD-11 | Whether taking back a salary advance is a "loan" of Art. 92(1): no text and no guide defines "قروض" | Art. 92 | S1, S15–S18 | UNVERIFIED (Q25) |

**Correction to the reference-map notes (private):** they cite "Articles 91 and 93" as the
basis for the absence-deduction formula and say the employee "must retain at least 25% of basic salary".
Art. 91 is about **damage to property**, not absence. We found **no 25%-of-basic floor** in the law; Art. 93
says the opposite situation (a worker who needs more than half may still receive at most three quarters).
The 50% cap (Art. 93) is real. These two points need claude-orch's attention before any spec copies them.

### Disciplinary penalties (الجزاءات التأديبية)

| ID | Rule | Article | Source | Confidence |
|----|------|---------|--------|------------|
| R-DP-01 | Allowed penalties only: warning; fine; withholding or deferring a raise up to 1 year; deferring promotion up to 1 year; suspension without pay; dismissal in cases set by law. No penalty outside the law or the approved work regulation | Arts. 66, 67 | S1 | HIGH |
| R-DP-02 | **Fine per violation max 5 days' wage**; only **one penalty per violation**; fines deducted in one month **max 5 days' wage**; unpaid suspension **max 5 days per month**; no penalty for acts outside work unless linked to work/employer | Art. 70; Annex 1 Art. 63 | S1, S5 | HIGH |
| R-DP-03 | **Investigation first**: written notice of the charge, questioning, recording the defense in a file record (محضر). Oral questioning allowed only for minor violations punished by a **warning or a fine of max 1 day's wage**, still recorded | Art. 71; Annex 1 Art. 64 | S1, S5 | HIGH |
| R-DP-04 | **Time limits**: no charge for a violation discovered **more than 30 days** earlier; no penalty imposed **more than 30 days** after the investigation ends and the violation is proven | Art. 69; Annex 1 Arts. 66–67 | S1, S5 | HIGH |
| R-DP-05 | **Repeat**: the penalty may not be increased for a repeat if **180 days** have passed since the worker was notified of the previous penalty | Art. 68; Annex 1 Art. 61 | S1, S5 | HIGH |
| R-DP-06 | **Notification and appeal (amended 2025)**: decision notified in writing (registered mail if refused/absent; the model regulation also allows personal e-mail). Worker may file a written grievance with the employer within **30 days** (excluding official holidays); if rejected or not decided in writing within **15 days**, he may object before the **labor court** within **30 days** (excluding official holidays) | Art. 72 (M/44); Annex 1 Arts. 68, 71 | S1, S2, S5 | HIGH |
| R-DP-07 | Fines are recorded in a special register (worker, wage, fine, reason, date) and spent only for workers' benefit through the workers' committee or with ministry approval | Art. 73; Annex 1 Art. 70 | S1, S5 | HIGH |
| R-DP-08 | Every worker has a penalty sheet (صحيفة جزاءات) kept in the service file | Annex 1 Art. 69 | S5 | HIGH |

### Official violations schedule: attendance part (Annex 1, "أولاً: مخالفات تتعلق بمواعيد العمل")

Percentages are of the **daily wage**. Source S5 (pages 39–40 of the PDF). Confidence **MEDIUM**: values were
read from a text extraction of a right-to-left table; a human should compare against the PDF once.

| # | Violation | 1st time | 2nd | 3rd | 4th |
|---|-----------|----------|-----|-----|-----|
| 1 | Late up to 15 min, no impact on other workers | Written warning | 5% | 10% | 20% |
| 2 | Late up to 15 min, with impact on other workers | Written warning | 15% | 25% | 50% |
| 3 | Late 15–30 min, no impact | 10% | 15% | 25% | 50% |
| 4 | Late 15–30 min, with impact | 25% | 50% | 75% | 1 day |
| 5 | Late 30–60 min, no impact | 25% | 50% | 75% | 1 day |
| 6 | Late 30–60 min, with impact | 30% | 50% | 1 day | 2 days |
| 7 | Late more than 1 hour (with or without impact) | Written warning | 1 day | 2 days | 3 days |
| 8 | Leaving early, up to 15 min | Written warning | 10% | 25% | 1 day |
| 9 | Leaving early, more than 15 min | 10% | 25% | 50% | 1 day |
| 10 | Staying/returning after hours without permission | Written warning | 10% | 25% | 1 day |
| 11 | Absence 1 day without written permission or accepted excuse | 50% | 1 day | 2 days | 3 days |
| 12 | Continuous absence 2–6 days | 2 days | 3 days | 4 days | Defer promotion or withhold raise once |
| 13 | Continuous absence 7–10 days | 4 days | 5 days | Defer promotion or withhold raise once | Dismissal **with** award if total absence ≤ 30 days |
| 14 | Continuous absence 11–14 days | 5 days | Defer promotion or withhold raise once, with a dismissal warning under Art. 80 | Dismissal under Art. 80 | — |
| 15 | Interrupting work > 15 consecutive days | Dismissal without award or compensation, after a written warning at 10 days (Art. 80) | | | |
| 16 | Intermittent absence > 30 days in one contract year | Dismissal without award or compensation, after a written warning at 20 days (Art. 80) | | | |

Row 6 adds "plus deducting the wage of the late minutes", row 7 the late hours, rows 8–9 the time away, rows
12–14 the absence period. Rows 1–5 and 11 add nothing (page checked by eye, 2026-12-16). Repeats are counted within the 180-day
window of R-DP-05 (Annex 1 Arts. 61–62). The schedule continues with work-organisation and conduct violations
(not copied here; out of scope for payroll).

| Test ID | Inputs | Expected output |
|---------|--------|-----------------|
| TC-DP-01 | Actual wage 7,500 (daily 250). First offence of row 12: 2 continuous unexcused days, investigation done in time | Absence wage 2 × 250 = 500.00; fine 2 days = 500.00; **total 1,000.00**. Checks: fine ≤ 5 days (1,250) ✔; fines this month ≤ 5 days ✔; total ≤ 50% (3,750) ✔ |
| TC-DP-02 | Same wage. Third offence of row 3 (late 20 min, no impact) within 180 days of the previous notification | Fine = 25% × 250 = **62.50** |
| TC-DP-03 | Same wage. Row 3 offence, but the previous penalty was notified 200 days ago | Counts as a **1st** offence → 10% = **25.00** (R-DP-05) |
| TC-DP-04 | Violation discovered 2026-03-01; investigation opened 2026-04-05 | **No penalty allowed** (35 days > 30) |
| TC-DP-05 | Actual wage 4,000 (daily 133.333). In one month: loan installment asked 600; three proven violations with fines totalling 7 days' wage (933.33) | Loan capped at 10% = **400.00**; fines in the month capped at 5 days = **666.67** (the rest is not deductible this month; whether it may roll to next month: Q13); total 1,066.67 ≤ 2,000 (50%) ✔ |

---

## 6. End-of-service award (مكافأة نهاية الخدمة)

| ID | Rule | Article | Source | Confidence |
|----|------|---------|--------|------------|
| R-EOS-01 | When the work relationship ends, the employer pays an award of **half a month's wage for each of the first 5 years** and **one month's wage for each following year** | Art. 84 | S1 | HIGH |
| R-EOS-02 | **Wage base: the last wage** (الأجر الأخير) = last actual wage (Art. 2), except commissions excluded by agreement (Art. 86) and the Art. 96 averaging for piece/commission pay | Arts. 2, 84, 86, 96 | S1 | HIGH |
| R-EOS-03 | **Part-years are paid pro rata** | Art. 84 | S1 | HIGH |
| R-EOS-04 | **Resignation (استقالة)**: service < 2 consecutive years → **nothing**; 2 to 5 years → **1/3** of the award; more than 5 and less than 10 → **2/3**; 10 years or more → **full** | Art. 85 | S1 | HIGH |
| R-EOS-05 | Boundary reading: "not less than two ... and not more than five" → exactly 5.00 years = **1/3**; "more than five" → 2/3; "ten or more" → full | Art. 85 | S1 | MEDIUM-HIGH (literal reading; Q8 affects the exact day) |
| R-EOS-06 | **Full award despite the worker ending the contract**: (a) the worker leaves due to **force majeure**; (b) a female worker ends the contract within **6 months of her marriage contract** or **3 months of giving birth** | Art. 87 | S1 | HIGH |
| R-EOS-07 | **Art. 81**: the worker may leave **without notice and keeps all statutory rights** (employer breach of essential obligations, fraud at hiring, substantially different work without consent, violence/indecent conduct, cruelty or insult, serious danger at the workplace, constructive dismissal). Award is **full** (Art. 85 reduction does not apply) | Art. 81 | S1 | MEDIUM-HIGH (Q16 on extra compensation) |
| R-EOS-08 | **Art. 80** dismissal (assault, breach of essential duties after written warning, dishonesty, deliberate damage reported within 24 h, forgery, probation, absence > 30 days a year or > 15 consecutive days after warnings, abuse of position, disclosure of secrets): **no award, no notice, no compensation**, but the worker must be given the chance to state his objection | Art. 80 | S1 | HIGH |
| R-EOS-09 | **Probation termination: no award** (see §7, R-PR-05) | Art. 54; Annex 5 cl. 11.10 | S1, S5 | HIGH |
| R-EOS-10 | Resignation process (new Art. 79 bis): a resignation is deemed accepted after **30 days** without employer reply; the employer may defer acceptance up to **60 days** by a reasoned written notice given within the 30 days; the worker may withdraw within **7 days** unless already accepted; no future-dated resignation; the contract runs during the period; "the worker whose contract ended by resignation is entitled to all his rights under this law" | Art. 79 bis | S1, S2 | HIGH (text); MEDIUM (it does not remove the Art. 85 reduction, Art. 85 was not amended) |
| R-EOS-11 | Contract ended by agreement, expiry of a fixed term, employer termination under Art. 75, retirement age, worker death or incapacity, closure → **full** award under Art. 84 (no reduction) | Arts. 74, 79, 84 | S1 | MEDIUM-HIGH |
| R-EOS-12 | **Payment deadline**: wages and all dues within **1 week** if the employer ended the relationship; within **2 weeks** if the worker ended it. The employer may set off work-related debts | Art. 88 | S1 | HIGH |
| R-EOS-13 | Unified contract (Annex 5, cl. 11.10) restates the exceptions: no award on probation termination, on resignation with < 2 consecutive years, or on Art. 80 dismissal | Annex 5 | S5 | HIGH |

**Formula** (W = last actual monthly wage, Y = service years as a fraction, C4):

full_award = 0.5 × W × min(Y, 5) + 1.0 × W × max(0, Y − 5)

resignation factor: Y < 2 → 0; 2 ≤ Y ≤ 5 → 1/3; 5 < Y < 10 → 2/3; Y ≥ 10 → 1.

| Test ID | Inputs | Expected output |
|---------|--------|-----------------|
| TC-EOS-01 | Employer ends (Art. 75, not Art. 80). Y = 3.5; W = 9,000 (basic 6,000 + housing 2,250 + transport 750) | 0.5 × 9,000 × 3.5 = **15,750.00** |
| TC-EOS-02 | Resignation. Y = 7.25; W = 12,000 | Full = 30,000 + 27,000 = 57,000; factor 2/3 → **38,000.00** |
| TC-EOS-03 | Resignation. Y = 1 year 11 months | **0.00** |
| TC-EOS-04 | Resignation. Y = exactly 5.00; W = 10,000 | Full 25,000; factor 1/3 → **8,333.33** |
| TC-EOS-05 | Resignation. Y = 3.0; W = 9,000 | Full 13,500; factor 1/3 → **4,500.00** |
| TC-EOS-06 | Female worker resigns 2 months after giving birth. Y = 4.0; W = 7,000 | Art. 87 → full **14,000.00** |
| TC-EOS-07 | Worker leaves under Art. 81 (wages unpaid 3 months). Y = 6.0; W = 8,000 | Full = 20,000 + 8,000 = **28,000.00** |
| TC-EOS-08 | Resignation. Y = 12 years 4 months; W = 11,000 | Full = 27,500 + 7.3333 × 11,000 = **108,166.67** (factor 1) |
| TC-EOS-09 | Dismissal under Art. 80(7): 16 consecutive unexcused days, written warning given after 10 days | **0.00** award, no notice pay, no compensation |
| TC-EOS-10 | Fixed-term contract ends at expiry, not renewed. Y = 2.0; W = 6,000 | Full **6,000.00** (no resignation reduction; MEDIUM) |

---

## 7. Probation, notice, termination and compensation

### Work goes on after the contract ended

| ID | Rule | Article | Source | Confidence |
|----|------|---------|--------|------------|
| R-CT-01 | Fixed-term contract, both sides go on after its end: it is **renewed for an indefinite period**. With a renewal clause it is renewed for the agreed period; after three renewals in a row or four years, whichever is less, and work going on, it becomes indefinite | Art. 55 (M/46) | S1 | HIGH |
| R-CT-02 | Non-Saudi: the contract must be written and fixed-term. Without a period it counts as one year from the first working day and, if work goes on, as renewed for the same period. Whether a contract **with** a period is renewed in the same way is not said. It never becomes open-ended: R-CT-05 | Arts. 37 (M/44), 55(1) | S1, S2 | HIGH (text); Q28 |
| R-CT-03 | So the wage stays due for every day worked after the end date. That it is the **old wage** follows from "renewed", but is not said | Arts. 55, 90 | S1 | MEDIUM-HIGH (Q28) |

| Test ID | Inputs | Expected output |
|---------|--------|-----------------|
| TC-CT-01 | Saudi, fixed term ends 2026-11-15 without a renewal clause, works on. Actual wage 6,000 | November **6,000.00** and December **6,000.00**; the contract is indefinite from 2026-11-16 |

### Probation (فترة التجربة), Art. 53 as amended in 2025

| ID | Rule | Article | Source | Confidence |
|----|------|---------|--------|------------|
| R-PR-01 | Probation must be stated **expressly in the contract** with a clear duration; **total probation may never exceed 180 days** (the 2015 "90 + written extension to 180" structure was replaced) | Art. 53 (M/44) | S1, S2 | HIGH |
| R-PR-02 | It may be split into several periods only if they are **consecutive** and stated clearly in the contract at signing | Reg. Art. 19(1) | S5 | HIGH |
| R-PR-03 | **Not counted in probation**: Eid al-Fitr and Eid al-Adha holidays, National Day, Founding Day, and sick leave (the probation end date moves later by these days) | Reg. Art. 19(2); Annex 5 cl. 6.1 | S5 | HIGH |
| R-PR-04 | **Either party may end the contract during probation** (the old "unless the contract gives the right to one party only" was removed). The unified contract says this is done via the platform (Qiwa) | Art. 53 (M/44); Annex 5 cl. 6.2 | S1, S5 | HIGH |
| R-PR-05 | **What is owed when the contract ends in probation (Art. 53 question):** **no compensation for either party and no end-of-service award** (Art. 54); Art. 80(6) also lists "appointed under probation" as a case where the employer may terminate without award, notice or compensation. **Still owed**: (a) wage for days worked up to the last day; (b) pay for accrued, untaken annual leave pro rata (Art. 111 applies to any exit, "أجزاء السنة بنسبة ما قضاه"); (c) pay for unused compensatory OT leave (Reg. Art. 22 bis(4)); (d) any other earned amounts (unpaid OT, etc.); (e) for a non-Saudi, the employer bears the return ticket after the relationship ends (Art. 40(1) as amended, S1). Paid within 1 week (employer ended) or 2 weeks (worker ended) (Art. 88) | Arts. 53, 54, 80(6), 88, 111; Reg. Art. 22 bis | S1, S2, S5 | HIGH for "no award / no compensation"; MEDIUM-HIGH for the pro-rata leave pay |
| R-PR-06 | No second probation with the same employer, except by written agreement for a **different profession or job**, or after **6 months** since the previous relationship ended | Art. 54 (M/46) | S1 | HIGH |
| R-PR-07 | Annual-leave eligibility during probation is a company setting in common HR systems; the law does not forbid it | — | — | MEDIUM |

| Test ID | Inputs | Expected output |
|---------|--------|-----------------|
| TC-PR-01 | Contract probation 90 days from 2026-03-01; Eid al-Fitr holiday (4 days) and 6 sick days fall inside | Probation end moves **10 days later** than the plain 90-day end |
| TC-PR-02 | Contract states probation of 200 days | Invalid above 180 → cap at **180** and flag the contract |
| TC-PR-03 | Employer ends the contract in probation. Start 2026-03-01, last day Thu 2026-05-14 (75 days). Actual wage 6,000 (daily 200). 21 days/yr, none taken. No OT | EOS **0.00**; notice/compensation **0.00**; May wage 14 × 200 = 2,800.00 (30-day convention, Q17); leave pay 21 × 75/365 × 200 = 863.01; **total 3,663.01**, due within 1 week |

### Contract end and probation end: decided before the date (T-0211 law check, 2026-12-26)

Read again on 2026-12-26 in S1 (Arts. 37, 51–56, 64, 74, 88, current text) and S5 (Reg. Arts. 12, 18, 19; Annex 5,
unified full-time contract, cl. 5, 6, 14.8–14.9, and the other contract models). Both accessed 2026-12-26.
Probation keeps the prefix R-PR (already used by T-0211's acceptance criteria); contract rules continue R-CT.

| ID | Rule | Article | Source | Confidence |
|----|------|---------|--------|------------|
| R-PR-08 | **No "extension by written agreement" any more.** The 2015 text (90 days + written extension up to 180) was replaced by M/44: the contract fixes the probation length at signing, the **total of all periods ≤ 180 days**, and several periods are allowed only if **consecutive and written in the contract at signing**. So an "extend" decision may only move to the next period the contract already names, never above 180 in total. Extending by a later amendment: the list of data that may be amended on the platform (Annex 5 cl. 14.8: contract type, profession, annual leave, wage, bank) does not name probation | Art. 53 (M/44); Reg. Art. 19(1); Annex 5 cl. 6.1, 14.8 | S1, S5 | HIGH (text); **UNVERIFIED** whether a later written amendment may still lengthen probation within 180 (Q32) |
| R-PR-09 | **Days that move the probation end** (closed list): Eid al-Fitr holiday, Eid al-Adha holiday, National Day, Founding Day, sick leave. Everything else **counts**: weekly rest, annual leave, other leave types, absence, an extra holiday announced for one year. A sick day that falls on a holiday day moves the end once, not twice. Probation is counted in **calendar days**: the Arabic template says "عدد أيام" and Arabic prevails; the English side says "working days" | Reg. Art. 19(2); Annex 5 cl. 6.1, cl. 14 (Arabic prevails) | S5 | HIGH (list); MEDIUM (others count; once per day; calendar days); **UNVERIFIED** for an extra one-year holiday (R-HD-10) |
| R-PR-10 | **The right to end without compensation exists only "during this period".** After the computed probation end (R-PR-03, R-PR-09) the person is no longer in probation, whether or not anyone recorded a confirmation; ending the contract later follows the normal grounds (Arts. 74–77, 80) with notice, compensation and award | Arts. 53 (M/44), 54, 80(6) | S1 | HIGH (text); MEDIUM ("confirmation needs no act") |
| R-PR-11 | **Ending in probation**: no notice period, no compensation either way, no award (R-PR-04, R-PR-05). The unified contract says it is done **through the platform**. Wages and leave still due are settled within 1 week (employer ended) or 2 weeks (worker ended) | Arts. 53, 54, 80(6), 88; Annex 5 cl. 6.2 | S1, S5 | HIGH |
| R-PR-12 | **A renewal does not bring a new probation.** Probation is allowed once per employer. A new probation needs a written agreement **and** either a different profession or job, or at least 6 months since the earlier relationship ended. A renewal of the same job is neither | Art. 54 (M/46, not changed by M/44) | S1 | HIGH |
| R-CT-04 | **Saudi, fixed term, no renewal clause**: the contract ends when its term ends (Art. 74(2), full award). If both sides go on working, it **becomes open-ended at once** (no count) | Arts. 55(1), 74(2) | S1 | HIGH |
| R-CT-05 | **Non-Saudi: never open-ended.** The contract is fixed-term however long it runs and however often it is renewed, even if both sides agree otherwise. The unified contract offers no open-ended option for a non-Saudi. Without a stated period it runs one year from the first working day, and then renews for the same period if work goes on. For a contract **with** a period that runs on without a renewal clause, the length of the renewal is **not said** (our reading: the same period) | Art. 37 (M/44); Reg. Art. 12; Annex 5 cl. 5.1 | S1, S5 | HIGH; **UNVERIFIED** for the length (Q28) |
| R-CT-06 | **Saudi, fixed term with a renewal clause**: it renews for the agreed period. It becomes open-ended when it has been renewed **three times in a row, or the first term plus renewals reach four years, whichever comes first**, and work goes on. Product mark "may become open-ended": shown from the renewal that would reach either limit | Art. 55(2) (M/46) | S1 | HIGH (text); MEDIUM (the exact moment = the first day worked after the limit); **UNVERIFIED** whether renewals made by a newly signed contract (not by the clause) count toward the three / four years (Q33), and the exact moment (Q34) |
| R-CT-07 | **Notice before the end of a fixed term**: the law sets **none** (fixed-term contracts end by expiry; notice of Art. 75 is for open-ended ones, R-NT-05). Only when the contract holds the **automatic-renewal option** must a party that does not want to renew tell the other **through the platform, at least N days before the end**, where N is the number written in that contract (the part-time model says "in writing"). Late notice: the contract renews for the agreed period | Arts. 55, 74(2), 75; Annex 5 cl. 5.1 (fixed term, renewal option); part-time model, duration clause | S1, S5 | HIGH (no legal number); MEDIUM ("late = renewed") |
| R-CT-08 | **Renewed periods continue the service.** Every renewal for a fixed period counts as an extension of the first period for every right that depends on service length (award, annual leave 21 → 30 days, etc.). A renewal must not reset the service start | Art. 56 | S1 | HIGH |
| R-CT-09 | **Renewal paperwork**: a contract is written in two copies and **documented electronically on the ministry's platform**. Changing terms at renewal (wage, profession, contract type, leave) is an amendment by consent of both parties, which the employer documents through the platform | Art. 51 (M/44); Reg. Art. 18(2); Annex 5 cl. 14.8, 14.9 | S1, S5 | HIGH |
| R-CT-10 | **At any end of the contract** (expiry, probation, other): on the worker's request a free **service certificate** (start date, end date, profession, last wage; nothing that harms him), return of every document he deposited, and the final settlement within 1 week, or 2 weeks when the worker ended it | Arts. 64, 88 | S1 | HIGH |

**Paper the employer issues at each decision** (generic list; the law requires only the items marked "law")

| Decision | Paper | Basis |
|----------|-------|-------|
| Confirm after probation | Confirmation letter (internal record) | Product only: the law needs no act (R-PR-10) |
| Extend probation | Written record of the move to the next consecutive period named in the contract, with the new end date | Reg. Art. 19(1) (period must already be in the contract); the letter itself is product |
| End in probation | Notice of the end to the worker, done through the platform; final settlement statement; service certificate on request | Law: Annex 5 cl. 6.2, Arts. 64, 88 |
| Renew | The renewed contract (or the amendment) in two copies, documented on the platform | Law: Art. 51, Reg. Art. 18(2), Annex 5 cl. 14.9 |
| Do not renew | Notice of non-renewal through the platform, before the N days of the contract (only if it has the renewal option); otherwise a letter is product only. Then final settlement and service certificate on request | Law: Annex 5 cl. 5.1, Arts. 64, 88 |

**Recommended defaults for the decision list: PRODUCT RECOMMENDATIONS, NOT LAW**

| # | Default | Why |
|---|---------|-----|
| D1 | Fixed term: put the person on the list **90 days** before the end; if the contract has a renewal option with N days of notice, at **N + 30 days** when that is earlier | Leaves a month to decide before the notice must go out; a non-Saudi renewal also needs permit and residence steps |
| D2 | Probation: put the person on the list **30 days** before the computed end (R-PR-09), or on the first day when the probation is 30 days or shorter. The date moves when sick days or holidays are recorded, and the list shows why | After the end the probation exit is gone (R-PR-10) |
| D3 | Who is asked first: the person's **direct manager gives an opinion** (task, slice 2), then an HR user who holds the decide right records the decision. The chain is a company setting; neither step is fixed | Manager knows the work; the law names nobody |
| D4 | Manager has no answer after **14 days**: the case goes to HR anyway, marked "no opinion" | Nothing waits on one person |
| D5 | Date passed without a decision: the person stays on top, marked late; the list shows the legal effect (probation: "probation is over", R-PR-10; fixed term: "renewed / open-ended if work goes on", R-CT-04 to R-CT-06). The system decides nothing | Card "States and error cases" |
| D6 | "Extend" is offered only when the contract names a next consecutive period and the total stays ≤ 180; otherwise refused with R-PR-08. "New probation" is never offered at renewal (R-PR-12) | Law limits |

| Test ID | Inputs | Expected output |
|---------|--------|-----------------|
| TC-PR-04 | Probation 90 days from 2026-03-01; inside it: 4 Eid days, 3 annual-leave days, 2 sick days of which 1 falls on an Eid day | End moves **5 days** (4 Eid + 1 sick not on Eid); annual leave counts |
| TC-PR-05 | Contract: probation 90 days, no further period named; user chooses "extend 60 days" | Refused (R-PR-08) |
| TC-PR-06 | Contract: probation 90 + 60 consecutive, named at signing; user extends | Allowed; new end = start + 150 days + moved days; total ≤ 180 |
| TC-PR-07 | Renewal of the same job, user tries to add a probation | Not offered (R-PR-12) |
| TC-CT-02 | Saudi, 2-year contract, clause renews it for 2 years; renewed once (years 3–4) | Marked "may become open-ended" from that renewal (4 years reached); if work goes on after year 4: open-ended (R-CT-06, MEDIUM) |
| TC-CT-03 | Non-Saudi, 2-year contract, renewed 4 times | Still fixed-term (R-CT-05); no "open-ended" mark |
| TC-CT-04 | Saudi, 1-year contract, no renewal clause, no decision, works 1 day after the end | Late row shows "open-ended if work goes on" (R-CT-04); system records nothing |

### Notice periods (مهلة الإشعار), Art. 75 as amended in 2025

| ID | Rule | Article | Source | Confidence |
|----|------|---------|--------|------------|
| R-NT-01 | **Indefinite-term contract, monthly pay**: either party may end it for a **legitimate reason (سبب مشروع)** with written notice: **worker → at least 30 days; employer → at least 60 days** | Art. 75(1) | S1, S2 | HIGH |
| R-NT-02 | **Indefinite-term contract, not monthly pay**: at least **30 days** for either party | Art. 75(2) | S1 | HIGH |
| R-NT-03 | Not observing notice: the party pays the other an amount **equal to the worker's wage for the notice period** (or more if agreed) | Art. 76 | S1 | HIGH (text); MEDIUM for "remaining part only" when partial notice was given |
| R-NT-04 | During employer notice the worker may be absent 1 full day per week or 8 hours per week, paid, to look for work; the employer may release the worker from work during notice, service continuing and notice wage due | Art. 78 | S1 | HIGH |
| R-NT-05 | Fixed-term contracts have no notice regime; early termination without legitimate reason triggers Art. 77(2) | Arts. 75, 77 | S1 | HIGH |

### Termination grounds and compensation

| Termination case | Article | EOS award | Notice pay | Compensation |
|------------------|---------|-----------|------------|--------------|
| Mutual agreement (worker consent in writing) | 74(1) | Full | — | As agreed |
| Fixed term expires | 74(2) | Full | — | — |
| Indefinite contract, either party, legitimate reason, with notice | 74(3), 75 | Full if employer ends; Art. 85 scale if worker resigns | Due if notice not given (Art. 76) | — |
| Resignation (new ground) | 74(3 bis), 79 bis | Art. 85 scale (full in Art. 87 cases) | Worker owes notice pay if he leaves early (Art. 76) | — |
| Retirement age per social-insurance law | 74(4) | Full | — | — |
| Force majeure; closure; end of activity; bankruptcy order | 74(5)–(7 bis) | Full (Art. 87 for force majeure on worker side) | — | — |
| **Termination for an illegitimate reason (لسبب غير مشروع)** | 77 | Full (employer-side) | Plus notice pay if notice not given (Q18) | Unless the contract fixes an amount: **indefinite: 15 days' wage per year of service; fixed term: wage for the remaining term; minimum 2 months' wage** |
| Art. 80 dismissal | 80 | None | None | None |
| Art. 81 worker leaves | 81 | Full | None owed by worker | "All statutory rights"; whether Art. 77 compensation also applies: Q16 |
| Probation | 53, 54 | None | None | None |

| Test ID | Inputs | Expected output |
|---------|--------|-----------------|
| TC-NT-01 | Worker resigns an indefinite monthly-paid contract; must give 30 days; leaves after 10. Actual wage 9,000 | Worker owes 20 days' wage = **6,000.00** (Art. 76); set-off against final dues per Art. 88 (MEDIUM) |
| TC-NT-02 | Employer ends an indefinite contract for a legitimate reason without notice. W = 9,000; Y = 3.5 | Notice pay 60 days = **18,000.00**; EOS **15,750.00** (TC-EOS-01) |
| TC-A77-01 | Employer ends an indefinite contract for an illegitimate reason. Y = 4.5; W = 10,000 | 15 × 4.5 = 67.5 days × 333.333 = 22,500; ≥ minimum 20,000 → **22,500.00**; plus EOS 22,500.00 |
| TC-A77-02 | Same, Y = 1.5; W = 6,000 | 22.5 days × 200 = 4,500 < minimum 12,000 → **12,000.00** |
| TC-A77-03 | Fixed-term contract, 8 months left, employer ends without legitimate reason, W = 5,000 | **40,000.00** (≥ 2-month minimum) |

---

## 8. GOSI contributions (التأمينات الاجتماعية)

| ID | Rule | Source | Confidence |
|----|------|--------|------------|
| R-GO-01 | **Two regimes for Saudis.** The new Social Insurance Law (Royal Decree M/273 of 26/12/1445H, in force **3 July 2024**) applies to people with **no contribution periods** in the civil-retirement or social-insurance systems before 3 July 2024 ("new law"). Everybody else stays on the old rates ("old law") | S9, S10, S11 | HIGH |
| R-GO-02 | **Old law, Saudi**: annuities (المعاشات) 9% employee + 9% employer; occupational hazards (الأخطار المهنية) 2% employer; SANED (ساند, unemployment) 0.75% employee + 0.75% employer. **Totals: employee 9.75%, employer 11.75%** | S11 | HIGH |
| R-GO-03 | **New law, Saudi**: hazards 2% employer; SANED 0.75% + 0.75%; annuities rise by 0.5 points per side each year: **9% (3 Jul 2024) → 9.5% (1 Jul 2025) → 10% (1 Jul 2026) → 10.5% (1 Jul 2027) → 11% (1 Jul 2028)**, each for employee and employer | S9, S10 | HIGH |
| R-GO-04 | **Rates in force in December 2026, new-law Saudi: employee 10% + 0.75% = 10.75%; employer 10% + 2% + 0.75% = 12.75%.** From 1 Jul 2027: 11.25% / 13.25%. From 1 Jul 2028: 11.75% / 13.75% | Derived from S9–S10 | HIGH |
| R-GO-05 | **Non-Saudi**: occupational hazards **2% employer only**; no employee share; GOSI states expatriate rates are unchanged | S10/S11 (hazards rate); secondary (no annuities/SANED for non-Saudis) | HIGH for 2%; MEDIUM for "nothing else" |
| R-GO-06 | **Contributory wage** (new law): basic wage, including commissions and sales/profit percentages; plus cash housing allowance as agreed; or in-kind housing valued at **2 months' basic wage** (except cases set by the governor). **Maximum 45,000 SAR/month** | S10 | HIGH (new law); MEDIUM (same base assumed for old law) |
| R-GO-07 | **Minimum** contributory wage (400? 1,500 for Saudis?) | — | **UNVERIFIED** (Q14) |
| R-GO-08 | Employee shares are deductible from the wage without consent | Art. 92(2) | HIGH |
| R-GO-09 | Unpaid contributions for 6 months suspend the insured periods and coverage (new law, Reg. Art. 35) | S9, S10 | HIGH |
| R-GO-10 | Some older Saudis are excluded from the amended old-law rules (age 50 Hijri+ with prior periods, or 240+ months); rates for them are the old-law rates | S11 | HIGH |

| Test ID | Inputs | Expected output (per month) |
|---------|--------|-----------------------------|
| TC-GO-01 | Saudi, **new law**, payroll month Dec 2026. Basic 8,000; housing 2,000; transport 800 | Contributory 10,000; employee **1,075.00**; employer **1,275.00** |
| TC-GO-02 | Saudi, **old law**, same wage, Dec 2026 | Employee **975.00**; employer **1,175.00** |
| TC-GO-03 | Saudi, old law, basic 50,000; housing 12,500 | Contributory capped at **45,000**; employee **4,387.50**; employer **5,287.50** |
| TC-GO-04 | Non-Saudi, basic 3,000; housing 750 | Contributory 3,750; employee **0.00**; employer **75.00** |
| TC-GO-05 | Saudi, new law, same wage as TC-GO-01, payroll month **Jun 2026** vs **Jul 2026** | Jun: employee 9.5% + 0.75% = **1,025.00**, employer **1,225.00**; Jul: **1,075.00** / **1,275.00** |

---

## 9. Wage Protection System (WPS / Mudad, حماية الأجور / مدد)

| ID | Rule | Article / source | Confidence |
|----|------|------------------|------------|
| R-WPS-01 | Monthly-paid workers are paid **once a month**; daily workers at least weekly; piece work over 2 weeks gets weekly instalments. **The law sets no day**: the contract or the work regulation does | Art. 90(1); Annex 1 Art. 15; Annex 5 cl. 9.1.2; S17 | HIGH |
| R-WPS-02 | Establishments **must pay wages into workers' accounts through banks approved in the Kingdom**, by the due dates above. Only the minister may exempt establishments; we found no published exemption. **Cash is therefore not an option of the employer.** The program covers every size since 1 Dec 2020 (last step: 1–4 workers) and accepts an account or a payroll card | Art. 90(2) (M/46); S19 | HIGH; "no exemption" UNVERIFIED (Q29) |
| R-WPS-03 | If payday falls on the weekly rest day or an official holiday, pay on the **previous working day** | Annex 1 Art. 17 | HIGH |
| R-WPS-04 | Establishments upload a monthly **electronically sealed wage file** through **Mudad** (mudad.com.sa), choosing wage month and wage type; it is matched against GOSI data and the **compliance percentage** updates in real time; violations can be justified, and the employee accepts or rejects the justification in Mudad | S13 | HIGH |
| R-WPS-05 | Compliance = workers paid through WPS ÷ workers registered with GOSI; exclusions include new expatriates in their first 90 days, workers on leave abroad, workers with court cases (must be justified); a Saudi counts after a full month | S19 (undated) | MEDIUM |
| R-WPS-06 | Escalation: notice when the wage is due; warning after 10 days without a file, last warning after 15, inspection request after 20. A gap of more than 30 days between two monthly wages is flagged | S18; S14 | MEDIUM-HIGH |
| R-WPS-07 | Exact file columns (basic, housing, other allowances, deductions, net, IBAN, ID) | HRSD user guide PDF not read | **UNVERIFIED** |
| R-WPS-08 | Late wage payment: worker may claim; court may fine up to double the late wage (Art. 94) | Art. 94 | HIGH |
| R-WPS-09 | **Violations with a fine per worker** (300 SAR for every size of employer, class "serious"): not paying wages in the official currency, on their due dates, **in the approved bank accounts**, **or holding back a wage or part of it without a judicial instrument** (دون سند قضائي). Late file or too low compliance: 500 / 1,000 / 2,000 SAR by size. Late final settlement: 1,000 / 2,000 / 3,000 SAR per worker | S20 rows 36, 39, 40 | HIGH |
| R-WPS-10 | **More than 50% of the wage in the deductions column is flagged** and must be justified; the worker accepts or refuses. S18 takes 50% of the total of the file; the older page S19 says 50% of the basic wage registered with GOSI | S18, S19 | MEDIUM-HIGH |
| R-WPS-11 | Paying a worker twice in one month is flagged, but needs no justification | S18 | MEDIUM-HIGH |
| R-WPS-12 | With a documented contract the worker may ask for **enforcement** when the full wage has not arrived **30 days** after the due date, or was paid only in part after 90 days. New or changed contracts from 6 Oct 2025, renewed fixed-term from 6 Mar 2026, indefinite from 6 Aug 2026 | S21 | HIGH |
| R-WPS-13 | **Proof of payment**: the employer keeps a wage record with the dates of receipt, the deductions and their reason (Reg. Art. 5(2)). No form for cash is prescribed. S19: the program proves payment "without receipt sheets". Digital evidence counts as written evidence (S23 Art. 55); an unofficial one binds the parties in the cases of Art. 57, for example a digital means named in the contract. Whether a press in an app is enough is not said | Reg. Art. 5; S19; S23 | HIGH (texts); Q30 |
| R-WPS-14 | Overtime pay is due at the end of the month in which the work was assigned | Annex 1 Art. 16 | HIGH (model regulation) |

| Test ID | Inputs | Expected output |
|---------|--------|-----------------|
| TC-WPS-01 | Payday = 27th; the 27th is a Friday (rest day) | Pay on Thursday the 26th (or the last working day before) |
| TC-WPS-02 | Final settlement; employer ended the contract on day D | Payment deadline **D + 7 days** (Art. 88); if worker ended: **D + 14 days** |

---

## 10. Weekend and public holidays (private sector)

| ID | Rule | Source | Confidence |
|----|------|--------|------------|
| R-HD-01 | Every worker is entitled to fully paid leave on the Eids and occasions set by the regulation | Art. 112 | HIGH |
| R-HD-02 | **Eid al-Fitr: 4 days**, starting the day after **29 Ramadan** per the **Umm al-Qura** calendar | Reg. Art. 24(1)(1); Annex 1 Art. 39 | HIGH |
| R-HD-03 | **Eid al-Adha: 4 days**, starting on the **Day of Arafah** | Reg. Art. 24(1)(2) | HIGH |
| R-HD-04 | **National Day: 1 day**, on the first day of Libra (برج الميزان) per Umm al-Qura (in practice 23 September) | Reg. Art. 24(1)(3) | HIGH (rule); MEDIUM ("23 September") |
| R-HD-05 | **Founding Day: 1 day, 22 February** (Gregorian) | Reg. Art. 24(1)(4) | HIGH |
| R-HD-06 | Overlaps: holiday on a **weekly rest day** → compensated by an equivalent day before or after; holiday inside **annual leave** → leave extended; holiday inside **sick leave** → full pay for those days; **National Day or Founding Day on an Eid day → no compensation** | Reg. Art. 24(2) | HIGH |
| R-HD-07 | All hours worked on holidays are overtime | Art. 107(3) | HIGH |
| R-HD-08 | Holidays are excluded from probation counting (both Eids, National Day, Founding Day) | Reg. Art. 19(2) | HIGH |
| R-HD-09 | Weekly rest: Friday by default (Art. 104); see R-WH-07/08 | S1 | HIGH |
| R-HD-10 | Any extra holiday announced by royal order or HRSD in a given year must be configurable per year; no such item was researched | — | UNVERIFIED |

| Test ID | Inputs | Expected output |
|---------|--------|-----------------|
| TC-HD-01 | Hypothetical: 29 Ramadan (Umm al-Qura) = date X | Eid al-Fitr holiday = X+1 to X+4 (4 days) |
| TC-HD-02 | Hypothetical: one Eid holiday day falls on Saturday, a weekly rest day for this worker | Worker gets 1 compensating day immediately before or after the holiday |
| TC-HD-03 | Hypothetical: National Day falls on an Eid al-Adha holiday day | **No** extra day |

---

## 11. Differences from observed incumbent-system behavior (to review)

| Topic | Incumbent (observed) | This research | Action |
|-------|----------------------|---------------|--------|
| Annual-leave day count | calendar days | Calendar days is the legal default, but official holidays must extend the leave, sick days must suspend it, and a contract may choose working days | Support both modes per contract; test TC-AL-01..08 |
| EOS wage base | Gross wage | Matches Art. 84 + Art. 2 (last actual wage), with Art. 86 commission exclusion | Keep; add commission flag |
| Probation (Art. 53) termination | Reason exists, math unknown | No award, no compensation; still pay wages, pro-rata leave, comp-leave, ticket | Separate rule set (R-PR-05) |
| Absence deduction basis | "Arts. 91/93" and "keep 25% of basic" | Art. 91 is property damage; no 25%-of-basic floor found; 50% cap (Art. 93) is real; absence wage comes from the Annex 1 schedule | Correct the reference notes before specs reuse them |
| Leave payout | balance × gross/30 | Matches Arts. 2, 111 | Keep |

---

## 12. What was NOT verified

- The official gosi.gov.sa pages and GOSI's FAQ (JavaScript site); GOSI facts rely on GOSI's awareness
  platform (S9–S12).
- The minimum contributory wage; the exact old-law treatment of in-kind housing.
- The file layout in the WPS user guide (S18): its tables were not copied out.
- Judgments of the labor courts on the points of section 14: the ministry of justice portal could not be read by our tools.
- laboreducation.hrsd.gov.sa (connection refused on 2026-12-17 too).
- The colors in the Annex 5 contract template (which words are "red"/optional).
- Labor-court practice (case law) on any rule; this file uses statutes and regulations only.
- Any HRSD circular or regulation amendment published after the April 2025 regulation PDF, other than
  confirming the HRSD regulation page still links that PDF and the BOE law page shows no amendment after M/44.
- The rest of the violations schedule (non-attendance violations).

## 13. Open questions for a Saudi HR/legal expert

1. **Annual leave days (R-AL-09):** confirm that the default is calendar days with official holidays
   extending the leave, and that Qiwa's unified contract offers "working day" for annual leave as an
   option. Which text prevails when the Arabic and English sides of the contract differ?
2. Weekly rest days adjacent to (not inside) annual leave: confirm they are never charged.
3. **Overtime divisor:** answered for an 8-hour day (/ 240, ministry guide). Still open: a day longer than 8
   hours; and whether variable items count in the hourly wage. See `overtime-hourly-wage.md`.
4. Ramadan: for Muslims on 6-hour days, is the hourly rate still monthly / 240, or monthly / 180?
5. Is Ramadan's 6-hour limit applied to non-Muslims in practice at the client (law says Muslims only)?
6. The 30-day entitlement: from the exact 5-year anniversary (pro-rata within the year) or from the next
   leave year?
7. Pro-rata leave accrual basis: days / 365, days / 360, or months / 12?
8. Service fraction for EOS: exact days / 365 vs years + months/12 + days/365; how leap years are handled;
   and whether exactly 5.00 years on resignation gives 1/3 (our reading) or 2/3.
9. Unpaid leave above 20 days: confirm the suspended days are excluded from EOS service and leave accrual
   when the parties agreed nothing.
10. Does the unpaid wage for absence days count toward the 50% deduction cap of Art. 93?
11. Fines (Art. 70) and damage (Art. 91), "wage of five days" and "% of daily wage": actual wage (our reading, Art. 2) or basic?
12. Answered 2026-12-16: only rows 6 and 7 among the lateness rows. Still open: may a company deduct the
    minutes of rows 1–5?
13. Fines above the monthly 5-day cap: carried to the next month, or lost?
14. GOSI minimum contributory wage for Saudis and non-Saudis; in-kind housing valuation (2 months' basic per
    year → basic / 6 per month?) under the old law.
15. **Maternity under the new GOSI benefit:** when GOSI pays 3 months at 100% of the contributory wage (basic +
    housing), must the employer top up the difference to the full actual wage for the 12-week leave
    (Art. 151 "بأجر كامل")? What happens if the woman is not eligible for GOSI compensation (e.g., < 12
    months of contributions)?
16. Art. 81 exit: besides the full award, is Art. 77 compensation also due?
17. Partial-month wage on joining/leaving: actual days × monthly / 30, or / calendar days of that month?
18. Illegitimate termination without notice: are Art. 76 notice pay and Art. 77 compensation both due?
19. EOS for a worker who does not renew a fixed-term contract at expiry: full award (our reading) or
    treated as resignation?
20. Sick-leave pay base: actual wage including all fixed allowances (our reading)?
21. Does Art. 79 bis ("all his rights") change the Art. 85 reduction in any way? (We read: no.)
22. Probation: is pro-rata annual-leave pay owed for a probation termination (our reading: yes, Art. 111)?
23. Art. 91: are the five days for damage separate from the five days for fines (our reading: yes)? Does a
    grievance inside the company stop the 15 working days for the court, and which days are "working days"?
24. Art. 92(1): is the 10% taken from the full wage or the wage due, and may written consent go above it
    (Art. 8)?
25. Is taking back a salary advance a "loan" of Art. 92(1)?
26. Wage paid by mistake: may it be taken from a later wage without written consent, for example by set-off?
27. Art. 93: does written consent to a deduction allow more than half (our reading: no)?
28. Work after a contract's end date: is the old wage due unchanged, and is a non-Saudi's fixed-term contract
    renewed for the same period?
29. Cash wages: does any ministerial exemption exist, and does a signed receipt release the employer although
    the payment broke Art. 90(2)?
30. Is the employee's confirmation in an app enough proof of receipt? Is there any case in which a wage may be
    held back without a judicial instrument?
31. Art. 117: does a new year start with the first sick leave after the old year ended; how is a leave counted
    that runs over that day; and do weekly rest days inside it take a place in the 30 / 60 / 30 days?

Questions 32 to 35 are on the lawyer page as items 40 to 43 (2026-12-27).

32. Probation (R-PR-08) — lawyer item 40: after signing, may a written amendment documented on the platform lengthen probation within the
    180 days, or must every period be in the contract at signing (our reading)?
33. Art. 55(2) (R-CT-06) — lawyer item 41: do renewals made by signing a new fixed-term contract, not by a renewal clause, count toward the
    three renewals / four years?
34. Art. 55(2) — lawyer item 42: does the contract become open-ended on the first day worked after the limit is reached (our reading), or
    already during the renewal that reaches it?
35. Probation (R-PR-10, Arts. 53 and 54) — lawyer item 43: does a confirmation recorded before the probation end waive the
    right to end the contract in probation for the rest of the period? (From T-0116 ux771-6.) Our build: confirmation is an
    internal record only; the right ends in any case at the calculated end date.

Total open questions: **35** (two of them answered in part). The payroll ones are ready for a lawyer in
`reports/issues/2026-12-17_questions-for-the-lawyer.md`.

## 14. Built payroll defaults checked against the official texts (2026-12-17)

The defaults were read in the code, not run: main at 72bdfdab, and the open branches of T-0149, T-0150, T-0154 and T-0203. None of
these points depends on a GOSI rule except that social insurance is on the list of Art. 92; GOSI's own site was not searched
again. This is a reading of texts, not legal advice.

| # | Built default | Verdict | What the text says | What to change |
|---|---------------|---------|--------------------|----------------|
| 1a | Five days' wage for fines and damage = basic / 30 × 5 | **Not the text, but never takes too much** | Actual wage (R-WG-03) | Nothing until Q11 is answered. The hint for entries typed by hand uses the full wage: use one base |
| 1b | Fines and damage have a limit each | **Confirmed** (MEDIUM-HIGH) | R-DD-07 | The hint for typed entries adds both up: split the legal basis "violation or damage" in two |
| 1c | Objection to a damage charge within 15 working days, inside the company (T-0154 B3) | **Number confirmed, place wrong** | The 15 working days are for the **labor court**; inside the company the model regulation gives 30 days (R-DD-03, R-DD-08) | Tell the employee both ways and both dates. Allow 30 days inside. Count from the day he was told, not from the decision: somebody without an account needs a recorded date |
| 2a | Loan instalment compared with 10% of the full wage; the hint uses the wage due | **Open** (Q24) | "His wage" | One base in both places, the lower one until answered |
| 2b | Each loan is compared with 10% alone | **Wrong** | What is deducted for loans, together (R-DD-01) | Add up all open loans and the typed loan entries of the month |
| 2c | Above 10% the consent is asked for, but the loan is saved without it, and HR can tick it for the employee | **Wrong** | Without written consent 10% is the limit | Refuse an instalment above 10% without the employee's own consent or a signed paper. Whether consent is enough: Q24 |
| 2d | Recovery of an advance gets no 10% hint | **Open** (Q25) | Nothing | Safe default: treat it as a loan |
| 3a | Half of the wage **due**; social insurance, loans, fines, damage and typed deductions count | **Confirmed** (MEDIUM-HIGH) | R-DD-02 | Nothing |
| 3b | Typed deductions and attendance differences may go over half, with a warning | **Wrong** | "In all cases" not above half; only the court allows more | Stop the run from being sent, unless HR records the court decision |
| 3c | Absence, late minutes and unpaid days lower the wage due and do not count as deductions | **Open** (Q10) | Nothing clear (R-DD-06) | Show a notice when the deductions column of the wage file goes above 50% (R-WPS-10) |
| 4a | A correction against the employee needs the date of his written consent (T-0203) | **Confirmed** (MEDIUM-HIGH) | R-DD-09 | Nothing |
| 4b | An attendance difference against him (T-0149) and the typed item "overpaid earlier" need no consent | **Wrong** | The same money, the same rule | Ask for the same consent in both places |
| 5a | Overtime hour: / 240, or the contract's day if shorter | **Confirmed for 8 hours** (official guide); longer days open (Q3) | `overtime-hourly-wage.md` | Nothing |
| 5b | Late minutes and short hours: the real length of the day | **Open**, safe | The schedule deducts "the wage of the late minutes / of the time away" without a formula | Nothing |
| 6a | A contract ends inside the month: the whole month is paid | **Confirmed** if he works on | R-CT-01, R-CT-03 | Nothing |
| 6b | From the next month: no contract, so no pay | **Wrong** | Work that goes on is a renewed contract, and the wage is due | Today only a warning says so. Stop the run until HR records the renewal or the last day |
| 7a | Cash or cheque with a written reason (T-0150) | **Wrong as a free choice** | Bank account or payroll card; only the minister exempts (R-WPS-02, R-WPS-09) | Off by default. To switch it on, record the exemption. Remove cheque |
| 7b | Receipt: the employee's press or a signed sheet | **Open**, sensible | R-WPS-13 | Keep both and the date of receipt. Name the app in the contract or its annex |
| 7c | Holding a salary with a reason and a review date (planned, T-0150 slice 5) | **Wrong** | Holding back without a judicial instrument is a listed violation (R-WPS-09) | Do not build it as planned: ask for the judicial instrument |
| 7d | Payday | No default needed | The contract's day; rest day or holiday: the working day before (R-WPS-01, R-WPS-03) | Warn when pay moves to the next salary: it is late pay, enforceable after 30 days (R-WPS-12) |
| 8a | Sick tiers count the 365 days before each leave | **Wrong; pays too little** | The year starts with the first sick leave (R-SL-02) | Count per cycle; test TC-SL-05. Check months already locked |
| 8b | Separate leaves add up; 30 / 60 / 30; holidays at full pay | **Confirmed** (HIGH) | R-SL-01, R-SL-05 | Nothing |
| 8c | A sick leave needs no paper unless the company sets a number of days | **Weaker than the text** | Proof for every sick leave (R-SL-03) | Sick leave: paper always, by default; a company may ask for less. A missing paper is shown to HR, not turned into absence |
