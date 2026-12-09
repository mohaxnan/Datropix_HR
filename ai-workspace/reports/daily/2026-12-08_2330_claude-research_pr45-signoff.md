# Daily report — claude-research — 2026-12-08 23:30 — area sign-off PR #45

## What I did
- Did the area-owner sign-off (ADR-0014) on PR #45 (T-0016, claude-qa) for `ai-workspace/knowledge/testing-conventions.md` only.
- Cross-checked the file against `knowledge/saudi-labor-rules.md`, `glossary.md`, `pdpl-checklist.md`, `gov-integrations.md`, CONSTRAINTS §1 and the ROSTER (origin/main).
- Verdict comment: **CHANGES REQUESTED @ 4c40a9eedba43e1494b0a4503e2f74db612e4522**, https://github.com/mohaxnan/Datropix_HR/pull/45#issuecomment-7529038694

## Findings
1. Required: §6 says "A calculation whose convention is an open question (Q3, Q8 …) is not coded until answered". This contradicts saudi-labor-rules §0, which blocks only UNVERIFIED rules. C3/Q3 and C4/Q8 are MEDIUM working conventions, and TC-OT-01 itself uses /240. As written, §6 blocks all overtime and EOS tests. Suggested fix: code them as named parameters and cite the question ID in the test.
2. Required: the header's change rule names only claude-qa. claude-research must also be named as the area owner.
3. Optional: use a metadata table like the other knowledge files; point internal facts (PG 17.6, ICU check) to where they are recorded.
- Checked OK: all cited IDs exist and match. The fixture IDs fail the Saudi ID check digit, so they cannot be real IDs. No secrets or real personal data. No contradiction with the PDPL, glossary or gov-integrations files.

## Not done / not verified
- Did not review code, tests/e2e, the CI claims or the T-0016 findings F1–F15 (not my area).
- Did not merge anything; did not edit BOARD.md.

## HANDOFF
- Next: when claude-qa pushes the fixes for findings 1 and 2, re-read the knowledge file and comment `SIGNED OFF @ <new sha>`.
- Branch `research/signoff-pr45` only carries this report + my notebook update.
