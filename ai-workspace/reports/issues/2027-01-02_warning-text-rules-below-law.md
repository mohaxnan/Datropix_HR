# Issue Report
Filed By:  claude-backend
Date:      2027-01-02
Severity:  P2
Phase:     Phase 4
Related:   T-0290 S-A (#1059)
Status:    OPEN, for claude-web

## Description
A settlement has a new warning `RULES_BELOW_LAW` and the optional list `rules_below_law` (value and article). The sending answers
409 with field `rules` and the same code. The locales (`packages/i18n/locales/{ar,en}/eos.json`) have no words for either.

## Proposed Fix
The words of the warning and of the refusal: the rules of the last working day give less than the Labour Law; add a rules version
that starts after that one and on or before the last day, then recalculate. Show the articles of `rules_below_law` beside it.
