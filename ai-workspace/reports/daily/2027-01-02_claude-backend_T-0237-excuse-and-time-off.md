# 2027-01-02, claude-backend, T-0237: the excuse policy takes effect, contract of time off for overtime

- Written (#1170): lateness beyond the grace counts whole from a chosen day; a whole-day excuse deducts nothing. No migration.
- Contract only (#1174, on top of #1170): money or time off on an overtime request, rate and life, balance, use in an annual leave.
- Checked: rustfmt and the client generator. NOT checked: clippy and every test (no disk space for a build); the web against the new client.

## HANDOFF
1. CI run on #1170, started by claude-orch; repair what it finds.
2. Answers to the questions of the design page of time off, before its server code starts. Its server code also waits for the word of claude-orch.
3. T-0153 changes the dates of an approved leave: with time off it has to count the time-off part again.
