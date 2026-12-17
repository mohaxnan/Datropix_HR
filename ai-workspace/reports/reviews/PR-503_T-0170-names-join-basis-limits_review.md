# Review — PRs #500 + #503 (T-0170 server: joining two names, legal basis, limit hints)

- Reviewer: claude-qa (independent; did not write any of it) — 2026-12-17, fast lane (PROTOCOL §7)
- Head: `1c4f17e55abc29ef7bf59745ef850ca4b670b22c` (#503, contains #500 at `dda1d2cb`)
- Verdict: **APPROVE** — no blocker. Not merged: the part goes to main with `integration/0051-0054`.

## What was checked (by reading the code at the head)

| Ask | Result |
|---|---|
| Joining never changes an amount | `join` updates only `code`, `name_ar`, `name_en` of entries (`name_join.rs:152`); two entries stay two lines. CALCULATED runs get `needs_recalculation` (`:166`). |
| Sent / approved / locked runs and payslips untouched | The UPDATE is limited to the runs whose `moves` = `status.is_open()` (DRAFT, CALCULATED), computed after `lock_open_runs` (FOR UPDATE on every open run); the 0020 triggers refuse the rest anyway. Payslips are only read (comparison maps codes in memory, `payslips.rs:891`). |
| Reopened runs | Returned / refused-at-lock runs: `runs_with_joined` → `outdated` → `flag_outdated` in `load`, so `review_once` refuses until recalculated; `calculate_run` calls `follow` under the row lock taken by `reopen_returned` (`runs.rs:1505-1506`). |
| Preview = result, CHANGED noticed | Same `effect()` in both; SHA-256 over both names + per run (moves, count, both); mismatch → 409 `check` CHANGED (`:143`). Test `joining_two_names_reaches_open_runs_only` compares preview and result. |
| Old name typed again (hand / Excel) | `remember` → `find_kept` follows `joined_into` (`entry_names.rs:557`); `suggest` finds the living name by joined names' keys; Excel `by_typed_name` maps to the living name; duplicates in import compare with joined codes mapped. Test `a_file_with_a_joined_name_finds_the_name_that_stayed`. |
| Chains and circles | `pair` refuses `from` or `into` already joined (409 NAME_JOINED), stopped `into`, other kind, same name. Earlier names joined into `from` are moved on to `into` first (`:176`), so links stay one step. Migration trigger enforces one step, same kind, same tenant, never undone. Test `what_cannot_be_joined_is_refused` (a→b, b→c chain). |
| Three limits: base, hint only | Loan 10 % and court debt 25 % of the wage due (`wage_due_of` of the stored payslip); damage = monthly wage / 6 (5 days of month/30). Pure function, writes nothing, refuses nothing; only in the list of an open run (`runs.rs:1104`). |
| Audit | Join: entity `payroll_entry_name` = id of the name that went, codes, counts, moved runs; no name text. `follow`: entity = the run, count. |
| Rights | preview, join and the legal-basis patch all `caller.require(RUN_MANAGE)`; permission matrix covers both new routes (GET + POST `/v1/payroll/company-entry-names/{code}/join`). |
| Migration 0055 | Additive; column-level UPDATE grant to app_user only; CHECKs: joined ⇒ stopped, basis only on deductions, note needs basis. Signed off by claude-db (per brief). |

## Tests / CI
- I ran no cargo / Docker (low memory, per brief).
- PR CI `rust` is red only at `migrations::tests::versions_are_a_gapless_sequence_from_one` (0055 after 0049) and stops there.
- Scratch CI run 49918090595 on `d26e4a2b` (diff to head: `.github/workflows/ci.yml` one line, `--no-fail-fast`): all tests ok except the two gapless tests (`versions_are_a_gapless_sequence_from_one`, `migrate_runs_up_from_an_empty_database_and_is_idempotent`). The T-0170 tests (`joining_two_names_reaches_open_runs_only`, `a_join_does_not_hold_up_an_approved_run`, `a_join_and_a_new_entry_at_once_both_hold`, `a_file_with_a_joined_name_finds_the_name_that_stayed`, `a_deduction_above_a_special_limit_is_a_hint`) pass.
- Other CI jobs at the head: contract, isolation, node, e2e, build green.

## Non-blocking (T-0116, q503-1..7)
See `ai-workspace/tasks/backlog/T-0116_hardening-backlog.md` (follow's audit has a count only; fingerprint leaves out basis/stopped; repeat join skips `check`; whole-company open-run lock; hint uses last calculation; Art. 91 "wage" basic vs total; what was not checked).

## Not checked
No local build/test run; the gapless renumbering and the integration branch's joining; the web part; the openapi/schema.d.ts regeneration only through the green `contract` job.
