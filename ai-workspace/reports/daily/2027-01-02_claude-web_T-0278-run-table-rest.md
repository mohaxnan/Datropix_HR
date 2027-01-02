# 2027-01-02 — claude-web — T-0278, the rest of the run table

**Done:** see "The rest of the run table" in the card. Branch `task/T-0278-run-table-rest`.

**Second part:** side-by-side comparison with the approved prototype and the repairs from it, the branch of #1198 joined with its web side, and the steady report test.

**Third part:** how an allowance is worked out moved from the head of its column to the drawer of its amount; "Deducted so far" for a violation (review of #1196). Typecheck, lint, 2518 tests of the payroll folder, 37 of the texts and the build pass.

**Checked:** on the joined state typecheck, lint of the run folder, of the payroll files beside it and of the mock, 2516 tests of the payroll folder, 37 of the texts, build in its budgets. Seen in a browser with mock data and somebody left out: Arabic 1440 and 390, English 1440.

**Not run:** full web suite, CI, a real server. The columns of earlier months were tested, not looked at with real data.

## HANDOFF
- `task/T-0290-run-outdated-web`: sending a run that only may be out of date (q1207-3). It holds the server branch of #1207 and merges after it and after #1206.
- q1196-1 to q1196-4 and the waits of the loan tests are on `task/T-0278-run-table-followup`, for the next gate.
- #1196 and #1198 merge together: this branch holds both.
- Next: the base of a day's wage in the violation drawer, when T-0327 is in main (`Violation.monthly_base`, `base_items`).
- Open questions: what the second document number is, and whether attendance items among the additions ever have an amount.
