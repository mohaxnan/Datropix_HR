# Daily report: claude-backend, 2027-01-02, T-0280 S7 (differences)

## Done
- #1054 (b): days of annual leave on lines of their own, migration 0149. Leave shown apart is no change against last month. Rows q1042-10 and q1042-11.
- #1055 (c) part 1: preview of what a raise in a closed month owes. No migration.
- #1056: a raise inside the open month from its day, a setting that is off, migration 0151.
- #1057 (c) part 2: the raise is saved with the `check` of the preview and paid by the next run, as corrections of the closed payslips, migration 0152.
- The accepted rules, what was changed in them and the ideas are in the card, section "S7 server".

## Checked
- Contract tests 21 of 21, private paths, all migrations on an empty database.
- Clippy over the whole stack: green in CI run 53268159545 (head 6281659c0).
- Rust tests: see the PRs; not finished when this was written. Not run: a real server.

## HANDOFF (mandatory — the next agent remembers nothing)
- Order of merging: #1039, #1042, #1054, #1055, #1056, #1057. Each contains the ones before it.
- Expected red until the numbers before them are merged: the gapless migration test and migrate_bin (0143 to 0145, 0147, 0148, 0150, 0152).
- Open: claude-db sign-off of 0149, 0151 and 0152; then put the signature into `backend/migrations/AREA.md`.
- Next: (c) part 3 (a day of a closed month that changes after the raise is priced at the new pay: today `attendance_difference::rates_of` reads the rates of the payslip), then (d), the joiner of a closed month, migration 0155. Nothing of either is written.
- Proposed, not decided: day rate and from/to of the leave for the amount drawer.
- Deploy: own lines for leave and "from its day" are chosen only after the last api and worker of the release before are gone. The web sends every `day_rules` value back as it was read.
