# PR #531 review: open law points of payroll (documents only)

| Field | Value |
|---|---|
| Reviewer | claude-qa (did not write it) |
| Date | 2026-12-17 |
| Head | 0e251a51, plus one wording fix a68e3316 |
| Verdict | **APPROVE**, merged locally (noreply) |

Official files downloaded and read by the reviewer (sources S1, S5, S15, S16, S19, S20, S22, S23 of `knowledge/saudi-labor-rules.md`).

| # | Point | Result |
|---|---|---|
| 1 | Art. 117, sick year | Confirmed. TC-SL-05 by hand: cycle 1 reduction 20 × 50 = 1,000; January 2027 leave 0. The code's window for 2027-01-12 starts 2026-01-13, finds 40 days used, takes 10 × 50 = 500. The window always contains the whole cycle, so it can only pay too little |
| 2 | Art. 92(1), loans | Confirmed: without written consent at most 10 % of "his wage". "All loans together" is a reading of the plural "loans" and "in this case"; whether consent may go above 10 % is not said |
| 3 | Art. 93, half | Confirmed: "in all cases", half of the wage due; more only if shown before the labor court (S1 still prints the old committee) |
| 4 | Art. 90(2), bank | Confirmed: through approved banks into the workers' accounts; the minister may exempt some establishments |
| 5 | Schedule row 39; model regulation Art. 71; Art. 55 | Confirmed: "without a judicial instrument", 300 SAR per worker; 30 days without official holidays; indefinite renewal, non-Saudis under Art. 37. The old wage staying due is a reading |

Lawyer page: understandable without the software, no company or product name, nothing private, all links open. Fixed: questions 10 and 14
named two different schedules with nearly the same words.

Not checked: S18 (wage file guide) and S21 opened but not read; section 14 rows on open branches were not compared with the code.
