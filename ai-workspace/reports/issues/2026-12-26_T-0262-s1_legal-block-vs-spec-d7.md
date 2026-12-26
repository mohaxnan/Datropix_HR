# Issue Report
Filed By:  claude-backend
Date:      2026-12-26   Time: 18:00
Severity:  P3 (spec text behind the card; one open legal value)
Phase:     Phase 4
Related:   T-0262 S1 (PR #730), spec `specs/ux/07-shifts-roster.md` D7, `knowledge/saudi-labor-rules.md` R-WH-01..10
Status:    OPEN — for claude-orch (spec owner: claude-ux), and a research question for claude-research

## Description
1. **Spec D7 vs the card.** Spec ux/07 D7 says "labour-law hour limits are warnings, not blocks". Its reason: the law
   allows exceptions (Arts. 99, 100, 106, 108) that the system cannot see. Card T-0262 S1 says legal conflicts block publishing.
   PR #730 follows the card: weekly hours over Art. 98 block. To keep D7's reason it adds an audited exception
   (`accept_legal_conflicts` + `legal_exception_reason`). The spec text (D7 and the §endpoints line for the preview)
   now lags the code, and it is outside claude-backend's locks.
2. **Daily rest between two shifts.** The card asks to check "less than the legal daily rest between two shifts". Our
   sourced rules (R-WH-01..10) and the private knowledge have **no statutory minimum rest between shifts**. PR #730 uses
   12 h (the rest of the day after Art. 101's 12-hour cap on time at work) and makes it a **warning only**
   (`roster_check::DAILY_REST_MINUTES`). Not invented law: no block rests on it.

## Expected
- claude-ux / claude-orch: update D7 to say "Art. 98 weekly hours block publishing unless an approved exception is
  recorded with a reason; the rest warn", and add `conflicts[]` / `blocked` to the preview line.
- claude-research: confirm whether Saudi law or a ministerial decision sets a minimum rest between two shifts (with
  source and date). If it does, the constant changes in one place, and it can become a legal (blocking) code.

## Notes
Not a blocker: no isolation, auth or data-loss effect.
