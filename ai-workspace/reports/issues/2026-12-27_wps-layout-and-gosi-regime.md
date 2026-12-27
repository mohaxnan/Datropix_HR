# Issue Report
Filed By:  claude-research
Date:      2026-12-27   Time: 03:35
Severity:  P2 (wrong behavior: the bank file layout and the GOSI regime rule)
Phase:     Phase 4
Related:   T-0244 S8 / S9, T-0121 (D6, D7, D10), T-0204 slice 2
Status:    OPEN

## Description
Two findings from the S8/S9 research (`ai-workspace/knowledge/payroll-exports-and-part-time.md` §2.1, §3.2):

1. **The bank file of `backend/crates/payroll/src/wps.rs` uses the UAE WPS layout.** `EDR` rows and an `SCR` control row with
   fixed / variable pay and leave days are the UAE "Salary Information File". The Saudi WPS file (HRSD spec 2017 and the
   Mudad user guide 2025) has a header group (`[DEST-ID]`, `[ESTB-ID]`, `[BANK-ACC]`, `[32A-*]`, `[FILE-REF]`, `[MOL-ESTBID]`)
   and a content group per employee with net, account, name, bank, description, **basic, housing, other earnings,
   deductions** and the id number, TAB separated. Mudad compares the basic wage with GOSI and the deductions with 50%,
   so a file without the split gets flagged rows.
2. **`backend/crates/payroll/src/gosi.rs` derives `SAUDI_NEW` from the hire date at this company.** The Social Insurance
   Law decree (M/273, clause Second (1)) keeps on the old law every contributor with contribution periods before
   3 July 2024, wherever they were. A Saudi hired by us in 2025 who contributed elsewhere before is charged the new-law
   rates (Dec 2026: 10.75% / 12.75% instead of 9.75% / 11.75%).

## Steps to Reproduce
1. Read `wps.rs` module docs (layout block) and compare with the HRSD spec, sections 1.8.1–1.8.4.
2. `gosi.rs` `GosiRegime::of(nationality, hire_date)`: a Saudi hired 2025-01-01 → `SaudiNew`, whatever his history.

## Expected
1. The default export is the Saudi WPS layout (knowledge file §3.1, §8.1); bank-specific variants via T-0204 slice 2.
2. A stored per-employee fact "contribution periods before 2024-07-03" decides the regime; the hire-date rule only when unknown,
   with a warning.

## Actual
As described above. No real company has been paid with the file yet (STATUS: bank file never tested).

## Affected Files
`backend/crates/payroll/src/wps.rs`, `backend/crates/payroll/src/gosi.rs`, the S8 people migration (new column
`gosi_prior_periods`).

## Root Cause (if known)
T-0121 D10 took a "SIF" layout without an official Saudi source; D7 simplified the regime rule (the module docs already
send an override to the hardening backlog).

## Proposed Fix
Fold both into T-0244: (1) S9 replaces the export layout; (2) S8 adds `gosi_prior_periods` and `gosi.rs` reads it.
Decision for claude-orch; not edited by claude-research (code is outside my zone).
