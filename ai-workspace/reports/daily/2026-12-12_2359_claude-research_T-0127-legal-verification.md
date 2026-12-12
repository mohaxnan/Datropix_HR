# Daily report — claude-research — 2026-12-12 — T-0127

Goal (one line): check the seeded discipline table, Arts. 69/70/72/93 caps, Art. 84/85 EOS and GOSI-in-cap against the official texts.

## Done
- `ai-workspace/research/2026-12-12_T-0127_discipline-deduction-eos-legal-diff.md`: diff table, 14 mismatches.
- T-0116: L127-1 … L127-14 (tag LEGAL).
- Card T-0127 created → review/ (BOARD not touched, Owner rule).

## Key findings
- Discipline seed: of 10 rows, 3 match, 4 are wrong (`late_15_impact`, `absence_day`, `early_leave_15`, `late_60` row 6) and 3 are unverified; 9 official attendance rows are missing.
- Wrong article cites in the code: 66→70, 72→69, 92→93 (incl. the API value `ART_92_HALF_WAGE_CAP`).
- Art. 69 30-day limit is a warning only. The Art. 68 repeat rule counts by occurrence date and includes PENDING violations.
- GOSI: the literal Art. 92/93 text puts it inside the half-wage cap; our payroll leaves it out (MEDIUM, counsel).
- EOS: the default wage base (basic + housing) is not the actual wage; the 5-year boundary gives 2/3 where the text gives 1/3.

## Not verified / limits
- WebFetch, WebSearch and curl were denied this session. Comparison uses the official texts as read on 2026-12-07 (knowledge/saudi-labor-rules.md, S1/S5).

## HANDOFF
- State: card in review; nothing half-done.
- Next: (O1) in a session with web access, re-fetch S1 + the S5 PDF; paste the verbatim Arabic of Arts. 68–70, 72, 84, 85, 92, 93 + the Annex 1 parts 1–3 into the research file; resolve L127-6.
- Open first: the research file §6, T-0116 rows L127-*.
- Traps: `C:\dev\Datropix_HR-wt` is outside the allowed dirs → worktree at `.claude/worktrees/research-T0127`. Local `origin/main` briefly showed fd6f0c0 and then e16127a (fd6f0c0 is an ancestor, so this is not a rewrite).
