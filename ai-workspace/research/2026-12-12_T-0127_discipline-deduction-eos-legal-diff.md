# T-0127 — Legal verification: discipline table, deduction caps, EOS fractions, GOSI vs half-wage cap

> **Research reference, not legal advice. Verify with Saudi counsel before production.**
> Author: claude-research · 2026-12-12 · Card: `tasks/review/T-0127_legal-verification-discipline-caps-eos.md`

## 0. Sources and how this was verified (read first)

| ID | Official source | URL | Retrieved |
|----|-----------------|-----|-----------|
| S1 | Labour Law (نظام العمل), M/51 1426H as amended by M/44 1446H, consolidated text, Bureau of Experts | https://laws.boe.gov.sa/BoeLaws/Laws/LawDetails/08381293-6388-48e2-8ad2-a9a700f2aa94/1 | 2026-12-07 |
| S2 | Umm al-Qura: text of the M/44 amendments | https://www.uqn.gov.sa/details?p=25379 | 2026-12-07 |
| S5 | HRSD: Implementing Regulation + annexes (PDF, 2025-04). Annex 1 = unified Work Regulation model (لائحة تنظيم العمل الموحدة / النموذجية) incl. جدول المخالفات والجزاءات | https://www.hrsd.gov.sa/sites/default/files/2025-04/%D8%A7%D9%84%D9%84%D8%A7%D8%A6%D8%AD%D8%A9%20%D8%A7%D9%84%D8%AA%D9%86%D9%81%D9%8A%D8%B0%D9%8A%D8%A9%20%D9%84%D9%86%D8%B8%D8%A7%D9%85%20%D8%A7%D9%84%D8%B9%D9%85%D9%84%20%D9%88%D9%85%D9%84%D8%AD%D9%82%D8%A7%D8%AA%D9%87%D8%A7.pdf | 2026-12-07 |

**Method and limit.** The official texts above were read directly by claude-research on **2026-12-07**
and recorded rule by rule in `ai-workspace/knowledge/saudi-labor-rules.md` (rule IDs R-DD-*, R-DP-*,
R-EOS-*). In **this** session (2026-12-12) the network tools (WebFetch / WebSearch / curl) were not
permitted, so the texts were **not re-downloaded**. The comparison below uses the 2026-12-07 reading.
Anything that reading did not cover is marked **UNVERIFIED**. Re-fetch S1 and S5 once and paste the
verbatim Arabic of Arts. 68–70, 72, 84, 85, 92, 93 and the Annex 1 schedule into a follow-up (open item O1).

Code compared (origin/main `e16127a`): `backend/crates/discipline/src/rules.rs` (`DEFAULT_TYPES`, caps),
`backend/crates/discipline/src/violations.rs`, `backend/migrations/0022_custody_discipline.sql`,
`backend/crates/payroll/src/calc.rs` (`wage_due`, `half_wage_cap`, `monthly_penalty_cap`),
`backend/crates/eos/src/rules.rs` (`default_rules`, resignation tiers).

Verdict key: ✅ matches · ❌ mismatch (LEGAL line in T-0116) · ⚠️ partial / interpretation · ❓ UNVERIFIED.

## 1. Article numbers: our code cites the wrong articles

| Topic | Our code cites | Official article (S1) | Verdict |
|-------|----------------|-----------------------|---------|
| Fine ≤ 5 days' wage per violation; fines ≤ 5 days' wage per month; unpaid suspension ≤ 5 days per month | Art. 66 (`rules.rs`, `payroll.rs`, `calc.rs`) | **Art. 70** (Art. 66 = the list of allowed penalties) | ❌ wrong cite, values OK |
| No charge for a violation discovered > 30 days earlier | Art. 72 (`violations.rs` `DISCOVERY_WINDOW_DAYS`) | **Art. 69** | ❌ wrong cite |
| Grievance 30 days → employer decides within 15 days → court within 30 days | — | **Art. 72** (as amended by M/44) | ❌ not implemented |
| Deductions ≤ half of the wage due | Art. 92 (`calc.rs`, payslip code `ART_92_HALF_WAGE_CAP`) | **Art. 93**. Art. 92 = the list of deductions allowed without consent (loans ≤ 10 %, social insurance, fines …) | ❌ wrong cite (API enum value too) |
| Repeat window 180 days | "the regulation's 180-day rule" | **Art. 68**; Annex 1 Art. 61 | ✅ cite OK, rule differs (§3) |
| EOS award / resignation fractions | Arts. 84 / 85 | Arts. 84 / 85 | ✅ |

The card brief itself used the same numbers (66 / 72 / 92). Following S1, the rules sit in Arts. 69, 70 and 93.

## 2. (a) Violation table seeded by T-0124 vs the official schedule (Annex 1, part 1 "مخالفات تتعلق بمواعيد العمل")

Percentages are of the daily wage. The official values come from a text extraction of the S5 table
(knowledge file §5, confidence MEDIUM: a person should compare against the PDF once).
`d(x)` in the code = x basis points of the daily wage.

| Our code | Our 1st / 2nd / 3rd / 4th | Official row | Official 1st / 2nd / 3rd / 4th | Verdict |
|----------|---------------------------|--------------|--------------------------------|---------|
| `late_15_no_impact` | warning / 5 % / 10 % / 20 % | 1 | warning / 5 % / 10 % / 20 % | ✅ |
| `late_15_impact` | 5 % / 10 % / 15 % / 20 % | 2 | warning / 15 % / 25 % / 50 % | ❌ all 4 steps |
| `late_30_no_impact` | 10 % / 15 % / 25 % / 50 % | 3 | 10 % / 15 % / 25 % / 50 % | ✅ |
| `late_30_impact` | 25 % / 50 % / 75 % / 100 % | 4 | 25 % / 50 % / 75 % / 1 day | ✅ |
| `late_60` (30–60 min, no impact split) | 25 % / 50 % / 75 % / 100 % | 5 (no impact) | 25 % / 50 % / 75 % / 1 day | ✅ for row 5 |
| ↳ same code | (as above) | 6 (with impact) | 30 % / 50 % / 1 day / 2 days, **plus the wage of the late minutes** | ❌ row 6 missing (merged into row 5) |
| `early_leave_15` | warning / 10 % / 25 % / 50 % | 8 | warning / 10 % / 25 % / **1 day** | ❌ 4th step |
| `absence_day` | 2 days / 3 days / 4 days / dismissal with award | 11 | **50 % / 1 day / 2 days / 3 days**, plus the wage of the absence day | ❌ all 4 steps (ours is much harsher, and dismissal at the 4th is not in the row) |
| — | — | 7 late > 1 hour | warning / 1 day / 2 days / 3 days | ❌ missing row |
| — | — | 9 early leave > 15 min | 10 % / 25 % / 50 % / 1 day | ❌ missing row |
| — | — | 10 staying / returning after hours without permission | warning / 10 % / 25 % / 1 day | ❌ missing row |
| — | — | 12 continuous absence 2–6 days | 2 / 3 / 4 days / defer promotion or withhold raise once | ❌ missing row (needs a penalty kind we do not have) |
| — | — | 13 continuous absence 7–10 days | 4 / 5 days / defer promotion or raise / dismissal with award if total absence ≤ 30 days | ❌ missing row |
| — | — | 14 continuous absence 11–14 days | 5 days + dismissal warning / dismissal (Art. 80) | ❌ missing row |
| — | — | 15 absence > 15 consecutive days | dismissal without award after a written warning at 10 days (Art. 80) | ❌ missing row |
| — | — | 16 intermittent absence > 30 days in a contract year | dismissal without award after a written warning at 20 days (Art. 80) | ❌ missing row |
| `smoking_prohibited_area` | 50 % / 1 day / suspension 2 / suspension 5 | part 2 (work organisation) | not read on 2026-12-07 | ❓ UNVERIFIED |
| `misuse_company_equipment` | warning / 50 % / 1 day / suspension 2 | part 2 | not read | ❓ UNVERIFIED |
| `assault_colleague` | dismissal without award × 4 | part 3 (behaviour) | not read | ❓ UNVERIFIED. Art. 80(2) names assault on the employer / manager / a superior; whether assault on a colleague is dismissal at the 1st time is a reading question |

Structural differences in the table model:

| Topic | Ours | Official | Verdict |
|-------|------|----------|---------|
| Penalty kinds | warning, deduction, suspension, dismissal with / without award | Art. 66 also has **withholding / deferring a raise (≤ 1 year)** and **deferring promotion (≤ 1 year)**, used by rows 12–13 | ❌ kinds missing |
| Beyond the 4th occurrence | 4th step repeats forever | no explicit rule read | ❓ UNVERIFIED |
| "Plus the wage of the late minutes / absence" | only in the name of `absence_day`; not computed by discipline (payroll deducts absence / late as not-earned pay) | added to rows 6–9 and 11–14 | ⚠️ OK if attendance / payroll always deducts it; Q12 open on which rows |

## 3. (b) Labour Law caps and time limits

| Rule | Official (S1) | Ours | Verdict |
|------|---------------|------|---------|
| Fine per violation | ≤ 5 days' wage (Art. 70) | `MAX_DEDUCTION_BP = 50_000` | ✅ |
| Fines deducted per month | ≤ 5 days' wage (Art. 70) | `monthly_penalty_cap` = basic × 5 / 30, rest carried | ✅ value; ⚠️ per run, not per calendar month (q311-2) |
| Unpaid suspension | ≤ 5 days **per month** (Art. 70) | ≤ 5 days per violation + a monthly money cap = 5 days' basic | ✅ (equivalent while each suspension day = basic / 30) |
| Wage basis of "days' wage" | "wage" = **actual wage** (Art. 2: basic + all allowances) | **basic / 30** for the fine, the daily wage and both caps | ❌ fines computed lower than the official %; caps also lower (conservative). Pick one basis by counsel; today the money of a penalty is understated |
| One penalty per violation | Art. 70 | one proposal per violation | ✅ |
| Discovery limit | **No charge** for a violation discovered > 30 days earlier (Art. 69) | warning `DISCOVERED_OVER_30_DAYS_AGO` only; recording still allowed | ❌ should block (or require an override with a reason) |
| Decision limit | No penalty > 30 days after the investigation ended and the violation was proven (Art. 69) | not checked (approval may be decided any time later) | ❌ missing |
| Grievance | written grievance within 30 days → employer decides **within 15 days** → labour court within 30 days (Art. 72, M/44) | no grievance step / deadline | ❌ missing |
| Repeat window | the penalty may not be increased if **180 days have passed since the worker was notified of the previous penalty** (Art. 68) | counts earlier violations by **occurrence date** in the 180 days before this occurrence, **including PENDING** ones (never notified) | ❌ anchor date + counts pending |
| Investigation before penalty | written charge, record of the defence; oral only for warning / ≤ 1 day fine (Art. 71) | free-text notes required | ⚠️ no "written charge / defence recorded" fields; OK as a first step |
| Half-wage cap | total deductions ≤ **half of the wage due** unless the labour court allows more; at most 3/4 (Art. 93) | `half_wage_cap(wage_due) = wage_due / 2`; `wage_due` = gross − absence − unpaid leave − late | ✅ value; Q10 open on whether not-earned pay counts |
| Loan installment | ≤ 10 % of the wage per installment (Art. 92) | not in scope here | ❓ not checked in this card |

## 4. (b) End-of-service award (Arts. 84 / 85)

| Rule | Official (S1) | Ours (`eos::rules::default_rules`) | Verdict |
|------|---------------|-------------------------------------|---------|
| Award | half a month's wage for each of the first 5 years, one month's wage for each later year (Art. 84) | `first_years 5`, `first_rate_bp 5000`, `after_rate_bp 10000` | ✅ |
| Part years | pro rata (Art. 84) | by days, `days_per_year 365` | ✅ (exact day method = Q8) |
| Wage base | the **last wage** = last **actual** wage (Arts. 2, 84), commissions excludable by agreement (Art. 86) | `wage_components = [Basic, Housing]` | ❌ default leaves out the other cash allowances (transport etc.) → award too low |
| Resignation < 2 years | nothing (Art. 85) | tier `0 → 0/1` | ✅ |
| 2 to 5 years | **"not less than two … and not more than five" → 1/3**, so exactly 5.00 years = 1/3 | tier `min_years 5 → 2/3`, compared as `service_days >= 5 × 365` → exactly 5 years = 2/3 | ❌ boundary (one day); MEDIUM, literal reading R-EOS-05 |
| > 5 and < 10 years | 2/3 | 2/3 | ✅ |
| ≥ 10 years | full | `min_years 10 → 1/1` | ✅ |
| Art. 87 exceptions (force majeure; woman ending within 6 months of marriage / 3 months of childbirth → full award) | Art. 87 | only `ForceMajeure` | ❌ already logged as w122-3 (not repeated) |

## 5. (c) Is GOSI inside the half-wage cap?

- Art. 92 lists **social insurance and other statutory contributions** among the deductions the employer
  may make **without the worker's consent** (R-DD-01, S1, HIGH).
- Art. 93 caps **the deducted amounts** at half of the wage due "in all cases", unless the labour court
  allows more (R-DD-02, S1, HIGH). The text as read on 2026-12-07 gives **no exception** for statutory
  contributions.
- **Reading (MEDIUM, counsel to confirm):** on the literal text, the GOSI employee share **counts inside**
  the half-wage cap. Our `half_wage_cap` comment says "GOSI (a statutory contribution) is not counted",
  so the budget for loans and penalties is not reduced by GOSI. With a ~10 % employee share, total
  deductions can reach about 60 % of the wage due before our cap binds. → ❌ LEGAL. The safe default is to
  subtract the GOSI employee share from the Art. 93 budget, and offer a setting only if counsel says otherwise.
- No official GOSI or HRSD text that says the opposite was found (UNVERIFIED either way beyond S1).

## 6. Mismatch list (each one is one LEGAL line in T-0116)

| ID | Mismatch | Severity |
|----|----------|----------|
| L127-1 | `late_15_impact` steps differ (official warning / 15 / 25 / 50 %) | money (penalty value) |
| L127-2 | `absence_day` steps differ (official 50 % / 1 / 2 / 3 days; no dismissal) | money + dismissal risk |
| L127-3 | `early_leave_15` 4th step 50 % vs 1 day | money |
| L127-4 | late 30–60 min **with impact** (row 6) merged into `late_60` | money |
| L127-5 | official rows 7, 9, 10, 12–16 missing; raise / promotion penalty kinds missing | coverage |
| L127-6 | smoking / equipment / assault rows not verified | UNVERIFIED |
| L127-7 | penalty money + caps on basic / 30 instead of the actual wage | money basis (with q311-3) |
| L127-8 | Art. 69 30-day discovery limit is a warning, not a block; 30-day decision limit missing | procedure |
| L127-9 | Art. 72 grievance (30 / 15 / 30 days) not implemented | procedure |
| L127-10 | repeat count anchored on occurrence dates and counts PENDING, not "180 days since notification" (Art. 68) | money (step escalation) |
| L127-11 | GOSI employee share left out of the half-wage cap (Art. 93) | money |
| L127-12 | EOS wage base default Basic + Housing instead of the last actual wage | money (EOS) |
| L127-13 | EOS resignation tier boundary: exactly 5 years gives 2/3, text gives 1/3 | money (EOS, edge) |
| L127-14 | code / API cite wrong articles (66 → 70, 72 → 69, 92 → 93; `ART_92_HALF_WAGE_CAP`) | docs / contract |

## 7. Open items
- O1: re-fetch S1 + S5 in a session with web access; paste verbatim Arabic of Arts. 68–70, 72, 84, 85, 92, 93
  and Annex 1 parts 1–3; compare the part 1 percentages against the PDF table (not only the text extraction).
- O2: Annex 1 parts 2–3 (work organisation, behaviour) to verify L127-6.
- O3: counsel: L127-7 (wage basis), L127-11 (GOSI in the cap), L127-13 (boundary), Q10 (not-earned pay in the cap).
