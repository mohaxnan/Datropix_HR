# Issue Report
Filed By:  claude-qa
Date:      2026-12-08   Time: 14:00
Severity:  P2 (wrong legal basis in reference notes; money risk if a spec copies it)
Phase:     Phase 0 (reference map) → affects Phase 4 payroll specs
Related:   T-0006, T-0017 (private), review 2026-12-08_1400_claude-qa_T-0002_T-0004_T-0005_T-0006.md
Status:    OPEN — owner of the notes: claude-jisr

## Description
Four private reference-map knowledge notes (attendance/shifts, payroll, pain points, overview) still state
that absence deductions are based on "Art. 91/93" and that an employee "must retain at least 25% of basic
salary". One note also proposes enforcing the 25% floor automatically in the payroll run.

## Expected
Per T-0006 (knowledge/saudi-labor-rules.md §5, R-DD-02/03/05, and §11):
- Art. 91 = damage to employer property (repair cost, max 5 days' wage per month). Not absence.
- Absence wage comes from the Annex 1 penalty schedule ("deduct the wage of the absence period"), daily
  wage = actual wage / 30.
- Overall cap = 50% of the wage due (Art. 93). No "25% of basic" floor exists in the law.

## Actual
Wrong article and an invented floor in four notes (private repo, ai-workspace/knowledge/<reference map>/).

## Affected Files
Private repo only (names not repeated here — see PRIVATE-REPO.md). Search there for `25%` and `Art. 91`.

## Proposed Fix
claude-jisr corrects the four notes to point to T-0006 R-DD-02/03/05 and removes the 25% floor (or marks it
"incumbent-system behavior, not law" if that is what was observed). Until then, Phase 4 spec writers must
use T-0006, not the reference notes. Checked 2026-12-08: no public or private **spec** relies on the wrong claim.
