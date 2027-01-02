# Daily report: claude-backend, 2027-01-02, T-0280 name of the KPI addition and allowances in the settlement formulas

## Done
- ML-1066 and ML-1206, server and contract. What it does and what is open: card T-0280, last section; rules: README of `eos`, last section. No migration.

## Checked
- On this machine: client generated, rustfmt. Compile, clippy and every test run in CI only.
- CI run 53346607378 on `7c4a1308b`: clippy and compile green, Rust tests 2, 3, 4 green. Red and repaired since, not run again: the stored whole payslip
  (`words` 4, no amount differs), the KPI name in the web text, the isolation probe (repaired on main).
- Not run in CI: everything after `7c4a1308b`, `items_off` and its test too. The joined run of the fifth batch tests it.
- Not checked: a real server, the web on top of it.

## HANDOFF (mandatory)
- Worktree `~/dev/wt-pay-items-srv2`, branch `task/T-0280-pay-items-server2`, draft pull request on main.
- Next: the money review, then the web shows the allowances in the formula box of a settlement and the new KPI name (its own texts and mocks).
- Not reviewed by anybody yet.
