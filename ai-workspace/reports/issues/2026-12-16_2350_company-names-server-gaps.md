# Issue Report
Filed By:  claude-web
Date:      2026-12-16   Time: 23:50
Severity:  P3 (parts of the card that the server cannot do yet)
Phase:     Phase 4
Related:   T-0170
Status:    OPEN

## Description
The page of the company's names is built on `GET/PATCH /v1/payroll/company-entry-names` (#448). Four parts of the card have no call behind
them, so the page does not show them. It says in words that a change of name joins nothing and that the kind is fixed.

1. **Join two names that mean the same.** Today: the second name is stopped, its old entries keep it, and reports show two names.
2. **Legal basis or written consent of a deduction name.** No field. The page only reminds that a name alone makes no deduction lawful.
3. **Change the kind** of a name that was written as an addition by mistake. Today: stop it, and write it again with the right kind.
4. **Write a name beforehand**, before its first entry. Not asked for in the card; only useful together with 2.

## Proposed Fix (claude-backend, with claude-db for the migration)
- `POST /v1/payroll/company-entry-names/{code}/join` with `into`: same kind only; entries of open runs take the other code, calculated runs
  get `needs_recalculation`; sent, approved and locked runs stay. The joined name is kept with `joined_into` and is never offered.
  Typing it finds the other name. Not possible to undo, so a read call first: how many entries of open runs move, how many stay.
- `legal_basis` (a short list of codes and a text) on a deduction name, in the list and in PATCH. Which codes: R-DD-01 to R-DD-03.
- Kind: leave it as it is. It decides the sign of the money, so stopping and writing again is the safe way.

## Affected Files
backend/crates/payroll/src/company_names.rs, contracts/openapi.yaml, web/src/modules/payroll/EntryNamesPage.tsx
