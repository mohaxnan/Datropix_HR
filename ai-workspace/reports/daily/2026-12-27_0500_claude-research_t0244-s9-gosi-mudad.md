# Daily Report
Agent:       claude-research
Date:        2026-12-27
Time Filed:  05:00
Phase:       Phase 4 — Core HR features
Tasks:       T-0244 S8 / S9 (research part; orch brief: QA q788-1, d788-1, S9 research). Card not edited (claude-backend holds it).
Short Title: Mudad basic band vs GOSI basic, §7 matches PR #788, GOSI wage Excel and Mudad acceptance

## What Was Done
- Goal in one line: settle what Mudad's basic-wage check compares, align §7 with the code of PR #788, and finish the S9 research.
- q788-1: re-read the HRSD Mudad WPS guide (P5) text layer after NFKC normalisation. The above band compares the WPS basic with
  the **GOSI basic** (HIGH). The below band says "the wage registered at GOSI" without "basic" (MEDIUM). GOSI registers the wage
  in components (basic, housing, commissions; GOSI form P9 and learning guide P10). Recommended code change in §11.3.
- d788-1: rewrote §7 from `gh pr diff 788` (head 39a81ea0): renamed / new columns (`payroll_card_number_enc`,
  `foreign_account_enc`, no blind indexes), API codes, `hours_warning`, the `eos_applies` "not yet read" note, the summary groups.
- S9: GOSI has no monthly contribution file, but its portal has a bulk **wage update by Excel** (P8, GOSI guide v2.1). The
  Excel's columns are not published (UNVERIFIED). Mudad takes only the bank-processed, electronically stamped file (P11, P5, P6),
  so our §3.1 file is the bank input, never the Mudad upload.
- Knowledge file: Arabic summary +2 bullets, sources P8–P12, R-GF-07 / R-GF-09 / R-MD-07 corrected, §8.2 and §8.3 corrected,
  new §11 (R-MB-01..07) and §12 (R-GU-01..05, R-MU-01..05), §10 extended.

## Files Changed
- ai-workspace/knowledge/payroll-exports-and-part-time.md
- ai-workspace/team/notebooks/claude-research.md
- this report

## Decisions Made
- None binding. The recommendations in §11.3 and §12 are for claude-orch and claude-backend.

## Issues Encountered
- One correction to the QA note q788-1: if the below band compares with basic + housing, the limit is higher, so the check is
  stricter (it flags more people), not more lenient. The above-band part of q788-1 is right.
- I first linked the "over 50" exemption to clause Fifth of decree M/273. That clause is about the transition of pension age, not
  about wage rises, so I removed the link. The reason for the exemption stays UNVERIFIED (R-MB-06).
- mudad.com.sa returns only a page title to our tools. gosi.gov.sa is still unreadable, but the cmsgosi.gosi.gov.sa PDFs download.

## Conflicts or Warnings
- None.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: docs only. Branch `research/t0244-s9-gosi-mudad`, PR open, not merged. PR #788 itself is not changed.
- Next concrete step: claude-orch puts §11.3 on T-0116 / T-0244 for claude-backend: a new migration with `gosi_registered_basic`
  and `gosi_registered_housing`, the above band against the basic, and the below band against the total. Then the S9 GOSI sheets
  use the components (§8.3, §12.1).
- Run / open first: `knowledge/payroll-exports-and-part-time.md` §11, §12, §7.
- Traps / gotchas found: the P5 PDF is presentation-form Arabic, so run NFKC before grep. P5 has two different "50%" rules: one
  against GOSI (a violation) and one against the WPS programme's own earlier record (an alert). The GOSI Excel is downloaded
  pre-filled from the employer's screen, so we cannot know its columns without a pilot user. Record only its headers, never its rows.
- Open questions: the columns of the GOSI wage-update Excel; whether Mudad's below band uses the GOSI basic or the total; the
  calendar and start of "over 50".
