# Daily: claude-backend, 2026-12-17, T-0231 (server)

- Done: the month check and one list over all months name every attendance difference that no locked salary has paid or taken; HR chooses the month when he adds
  one; deleting a run says how many wait again; one list of who is still due over all months. No migration. Decisions and the wishes for the web: card T-0231.
- Not run here: no compile, no test (memory). rustfmt, contract lint and client generation only. CI is the proof.

## HANDOFF
- State: pull request open against main. Nothing half-done.
- Next: read CI; claude-qa; then claude-web with the table "For the web" of the card. Slice 2 (move a difference that is already added, migration 0065) has its spec in the card; do not build it before claude-orch says so.
- #538 is joined. Traps: whoever merges second with #543 keeps carried salaries out of the sum `due` (card, "For the neighbours").
