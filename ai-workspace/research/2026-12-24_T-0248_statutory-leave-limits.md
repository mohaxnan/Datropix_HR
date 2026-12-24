# T-0248 S6 row 7 — Per-year and per-event limits on statutory leave types

> **Research reference, not legal advice. Verify with Saudi counsel before production.**
> Author: claude-research · 2026-12-24 · Card: `tasks/backlog/T-0248_leave-types-parity-remaining-slices.md` (S6 row 7, S2)
> Types checked: the statutory table of `tasks/done/T-0178_statutory-and-own-leave-types.md` (rules R1–R12).

## 0. Sources and method

| ID | Official source | URL | Retrieved |
|----|-----------------|-----|-----------|
| S1 | Labor Law (نظام العمل), Royal Decree M/51 of 23/8/1426H, consolidated text with amendment history, Bureau of Experts (هيئة الخبراء) | https://laws.boe.gov.sa/BoeLaws/Laws/LawDetails/08381293-6388-48e2-8ad2-a9a700f2aa94/1 | 2026-12-24 |
| S2 | Implementing Regulation of the Labor Law and its annexes, HRSD PDF (2025-04). Annex 1 = unified Work Regulation model; Annex 5 = unified employment contract | https://www.hrsd.gov.sa/sites/default/files/2025-04/%D8%A7%D9%84%D9%84%D8%A7%D8%A6%D8%AD%D8%A9%20%D8%A7%D9%84%D8%AA%D9%86%D9%81%D9%8A%D8%B0%D9%8A%D8%A9%20%D9%84%D9%86%D8%B8%D8%A7%D9%85%20%D8%A7%D9%84%D8%B9%D9%85%D9%84%20%D9%88%D9%85%D9%84%D8%AD%D9%82%D8%A7%D8%AA%D9%87%D8%A7.pdf | 2026-12-24 |
| S3 | Umm al-Qura gazette: text of the M/44 amendments (already recorded in `knowledge/saudi-labor-rules.md`) | https://www.uqn.gov.sa/details?p=25379 | 2026-12-07 (not re-read) |

**Method.** S1 page and S2 PDF were downloaded on 2026-12-24 and the article texts were read in full (Arabic). The
latest amending decree on the S1 page is still **M/44 of 8/2/1446H** (in force 20/8/1446H = 19 Feb 2025); no 1447H
amendment appears. Arts. 114, 116, 117, 160 carry no M/44 change; Art. 115 last changed by M/46 (1436H); Arts. 113 and
151 changed by M/44. Annex 1 of S2 repeats the same rules (Arts. 38, 40–44, 50) without adding any cap.

## 1. Answer in one line

**No statutory leave in the Labor Law or its regulation has a per-calendar-year day limit.** Every Art. 113 / 151 /
160 leave is granted **per event** ("عند زواجه", "في حالة وفاة…", "في حالة ولادة مولود له", "إجازة وضع", "يتوفى
زوجها"). The only limits are: Hajj once per service after 2 continuous years (Art. 114); the sick-leave tiers inside a
"sick year" that starts on the first sick day (Art. 117); exam leave = the actual exam days (Art. 115); unpaid leave =
whatever the parties agree (Art. 116). A per-year cap set on a statutory type would therefore refuse a second event that
the law pays (for example two deaths in the family in one year), i.e. go **below the floor** (T-0178 R9).

## 2. Table: type → limits → article

| Code (T-0178) | Per-event amount | Yearly cap | Once per service | Waiting period | Paid / unpaid | Article (text, S1 / S2) |
|---|---|---|---|---|---|---|
| `annual` | — | 21 days a year, ≥ 30 after 5 continuous years (entitlement, not a cap on events) | no | none | paid, in advance | Art. 109(1); Annex 1 Art. 33 |
| `sick` | — | **per sick year** from the first sick day: 30 full + 60 at 3/4 + 30 unpaid; not the calendar year | no | none | split by tier | Art. 117; Annex 1 Art. 41 |
| `marriage` | 5 days **per marriage** ("عند زواجه") | **none** | **no** (no text limits it to once) | none | full pay | Art. 113 (M/44); Annex 1 Art. 40(1) |
| `bereavement` | 5 days per death of spouse, ascendant or descendant, counted from the date of the event | **none** | no | none | full pay | Art. 113 (M/44); Annex 1 Art. 40(3) |
| `bereavement_sibling` | 3 days per death of a brother or sister, from the date of the event | **none** | no | none | full pay | Art. 113 (M/44, new); Annex 1 Art. 40(4) |
| `paternity` | 3 days per birth, inside 7 days of the birth date | **none** | no | none | full pay | Art. 113 (M/44); Annex 1 Art. 40(2) |
| `maternity` | 12 weeks per birth; the 6 weeks after delivery are mandatory; the other 6 weeks from at most 4 weeks before the expected date | **none** (per birth) | no | none | full pay (employer under the law; GOSI compensation question = Q15) | Art. 151(1) (M/44); Annex 1 Art. 50(1) |
| `maternity_unpaid` | (a) the days that bring the post-birth part up to 6 weeks when the birth is late; (b) plus one month "in all cases" | none (per birth) | no | after maternity of the same birth | **unpaid** | Art. 151(1) (M/44) |
| `newborn_care` | 1 month per sick or disabled newborn needing constant care, starting when maternity ends | none (per birth) | no | after maternity | full pay | Art. 151(2) (M/44); Annex 1 Art. 50(2) |
| `newborn_care_unpaid` | 1 month after `newborn_care` | none | no | after newborn care | **unpaid** | Art. 151(2) |
| `iddah` | at least 4 months and 10 days from the death (Muslim worker) | none (per death of husband) | no | none; starts on the date of death | full pay | Art. 160(1) (M/46 1436H); Annex 1 Art. 40(5) |
| `iddah_unpaid` | from the end of paid Iddah until delivery, if pregnant | none | no | after `iddah` | **unpaid** | Art. 160(1) |
| `iddah_short` | 15 days (non-Muslim worker) | none | no | none | full pay | Art. 160(2); Annex 1 Art. 40(6) |
| `hajj` | ≥ 10 and ≤ 15 days **including** the Eid al-Adha holiday | none (it is once) | **yes**: "لمرة واحدة طوال مدة خدمته إذا لم يكن قد أداها من قبل" | **2 continuous years** with this employer | full pay ("بأجر") | Art. 114 (unchanged); Annex 1 Art. 44 |
| `exam` | the actual exam days of a non-repeated year; needs employer approval of the study; asked ≥ 15 days before | none | no | none | full pay; forfeited if he did not sit the exam | Art. 115(1),(3) (M/46); Annex 1 Art. 43 |
| `exam_unpaid` | actual exam days of a repeated year, or without approval when no annual balance is left | none | no | none | **unpaid** | Art. 115(1),(2) |
| `dialysis` | each day of haemodialysis, with a report of the treating body | none | no | none | paid ("مدفوعة الأجر") | Annex 1 Art. 42 (regulation, not the law) |
| `unpaid` | the period the parties agree; the contract is suspended for the part above 20 days unless agreed otherwise | **no legal cap; employer consent is needed for each leave**, so a company limit is lawful | no | none | **unpaid** | Art. 116 (unchanged); Reg. Art. 25; Annex 1 Art. 38 |

Employer-side quota that is **not** a per-employee limit: Art. 114 lets the employer fix **how many workers** get Hajj
leave each year ("أن يحدد عدد العمال الذين يمنحون هذه الإجازة سنويًا"). That is a headcount per company per year, not a
day cap on one employee. Not in S2; a later setting if the Owner wants it.

## 3. What this means for S2 (recommendation to claude-orch / claude-backend)

1. **`max_days_per_year` stays NULL on every statutory code except `unpaid`.** Put it in the floor (`law::below_floor`):
   any non-NULL `max_days_per_year` on a statutory code other than `unpaid` = `BELOW_STATUTORY_MINIMUM` on
   `max_days_per_year`. Simplest DB form: the S2 CHECK `origin = 'COMPANY' OR code = 'unpaid' OR max_days_per_year IS NULL`.
2. **`unpaid` may take a yearly limit**: Art. 116 needs the employer's consent for every unpaid leave, so a company rule
   "at most N unpaid days a year" only tells the employee in advance what the employer will agree to. HR on behalf may
   still record more (consent given case by case) — product choice, not law.
3. **Per event stays `max_days`** (today's model). The reference's "one editable limit per type: per request or per year"
   (S6 row 7) is lawful only as "per event" for Art. 113 / 151 / 160 types. Marriage is per marriage, not per year:
   the reference's per-year reading of marriage is not in the text.
4. **Hajj** keeps `once_per_employment = true` and `min_service_days`. See §5 Q-L9 on 730 days vs two Hijri years.
5. **Exam** has no day number to cap: the days are the real exam days (proof may be asked, Art. 115(4)).
6. **Sick** keeps its own sick-year (SICK_TIERS); never a calendar-year limit.

## 4. Maternity in detail (and q592-1 "same birth")

Text of Art. 151(1) as amended by M/44 (S1, read 2026-12-24):
"للمرأة العاملة الحق في إجازة وضع بأجر كامل لمدة (اثني عشر) أسبوعاً، منها وجوبيًّا الأسابيع الستة التالية للوضع، ولها أن
توزع الأسابيع الستة المتبقية وفق ما تراه، ابتداءً من أربعة أسابيع قبل التاريخ المرجح للوضع … وفي حال قل المتبقي من مدة
الإجازة عن (ستة) أسابيع نتيجة تأخر الوضع عن تاريخه المرجح، فتحتسب المدة المكملة لها إجازة دون أجر. وفي جميع الأحوال يحق
للمرأة العاملة تمديد هذه الإجازة (شهراً) دون أجر."

| Point | Law | Source |
|---|---|---|
| Total | 12 weeks = 84 days, full pay | Art. 151(1) |
| Mandatory after birth | the 6 weeks that follow the delivery | Art. 151(1) |
| Earliest start | 4 weeks before the expected date (certified medical certificate) | Art. 151(1) |
| Late birth | if fewer than 6 weeks are left after the real birth, the top-up to 6 weeks is **unpaid** | Art. 151(1) |
| Extension | one month unpaid, "in all cases" | Art. 151(1) |
| Sick / disabled newborn | +1 month full pay after maternity, +1 month unpaid | Art. 151(2) |
| No dismissal | during pregnancy, maternity leave and illness from either (≤ 180 days a year) | Art. 155 (M/134 1440H) |
| Second birth in the same year | **the law counts per delivery ("الوضع"), not per year**: each birth opens a new 12 weeks, a new mandatory 6 weeks and a new unpaid month. No text limits the number of maternity leaves in a year or in the service. The old Art. 152 (half pay after 1 year, full after 3; no annual-leave pay in the same year as maternity) was merged into Art. 151 and dropped by M/46 1436H | Art. 151 (M/44); Art. 152 history on S1 |

**For q592-1.** The product must group maternity requests by **the birth**, not by the calendar year and not by the
exact `event_date` string: the expected date is replaced later by the real date (TC-ML-02), so the same birth can carry
two dates. A window around the date (`SAME_BIRTH_DAYS` = 84, as the extension and newborn care already use) is a
product heuristic, not law. It is safe: two real births of one woman cannot fall 84 days apart (a pregnancy that ends in a
live birth is far longer), so the 84-day window never merges two different births. The other way round it can fail: a very premature birth more than 84 days before the expected date would split one birth into two; R3 already refuses a start earlier than 28 days before the expected date, so HR must correct the expected date first (product note, not law). What happens when a birth is very
premature, a stillbirth or a miscarriage is not in the text (Q-L7 below). Twins = one delivery = one maternity leave
(reading of "الوضع"; Q-L8).

## 5. Findings beyond the question (for claude-orch)

- **F1 Iddah ends at delivery (Art. 160(1), Annex 1 Art. 40(5)).** "ولا يجوز لها الاستفادة من باقي إجازة العدة الممنوحة لها
  … بعد وضع حملها": if the widow gives birth during the 4 months 10 days, the rest of the paid Iddah lapses at delivery.
  T-0178 R6 does not model this (HR records the dates by hand). Suggest a help text on `iddah` for HR, or a rule later;
  how it interacts with her maternity leave is Q-L10.
- **F2 Calendar of the law is Hijri (Art. 10)** "تحسب جميع المدد والمواعيد المنصوص عليها في هذا النظام بالتقويم الهجري، ما لم
  ينص في عقد العمل أو لائحة تنظيم العمل على خلاف ذلك". The unified contract (Annex 5 cl. 6.14) says Gregorian. Our Hajj
  `min_service_days = 730` is two Gregorian years; with a Hijri contract two years are about 709 days, so 730 could refuse
  a worker the law already entitles (Q-L9). Same question already open for Iddah months (Q-L4) and "one month" (Q-L3).
- **F3 Marriage is per marriage, not once.** No text limits Art. 113 marriage leave to once per service or per year;
  our `marriage` is per request (`max_days = 5`), which matches.

## 6. Questions for the lawyer (added to `reports/issues/2026-12-17_questions-for-the-lawyer.md` as 29–33)

- **Q-L7** Does maternity leave (Art. 151) apply to a stillbirth, a very premature birth or a late miscarriage, and with
  what length?
- **Q-L8** Twins or more: one maternity / paternity leave for the delivery, or one per child?
- **Q-L9** Hajj "two continuous years" (Art. 114) and Art. 10: Hijri years unless the contract says Gregorian? Is 730
  days below the floor for a worker on a Hijri contract?
- **Q-L10** Widow pregnant during Iddah who gives birth: Iddah ends at delivery (Art. 160(1)); does her maternity leave
  (Art. 151) start then in full, and is the unpaid Iddah extension replaced by it?
- **Q-L11** May a company set a yearly limit on unpaid leave (Art. 116) in its work regulation, or must each request be
  judged alone? (Our reading: a limit is lawful, consent is the employer's.)

## 7. Not verified here

- GOSI maternity compensation and who pays (Q15) — not part of this question.
- Court practice on any of the points above; HRSD circulars after the April 2025 regulation PDF (none found linked).
