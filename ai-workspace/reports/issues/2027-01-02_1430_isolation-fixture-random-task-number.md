# Issue Report
Filed By:  claude-devops
Date:      2027-01-02   Time: 14:30
Severity:  P3 (minor)
Phase:     Phase 1
Related:   T-0148 (fixture), PR #1089 (where it was seen)
Status:    IN PROGRESS (branch task/T-0292-env-file-writers; resolved when it merges)

## Description
The `isolation` job can fail by chance. It is not an isolation fault: the fixture stops before the test checks anything.

## Steps to Reproduce
Rare. Seen in job 165012395313 (PR #1089, which changes no backend and no isolation file), test
`sql2_insert_with_tenant_b_fails_42501_and_writes_nothing_positive_control_succeeds`.

## Expected
The fixture never creates two tasks with the same number in one company.

## Actual
"seed public.task_events …: duplicate key value violates unique constraint \"tasks_tenant_id_number_key\"" (`tests/isolation/src/fixture.rs:203`).

## Affected Files
`tests/isolation/src/registry.rs`, macro `task_number!`

## Root Cause
`task_number!` drew one of 899,999 random numbers. The seed gives each company four tasks with it, and the number must be unique in the
company. The only other task of the company has the fixed number 999999, which the draw could not reach (100000 to 999998). So the
duplicate was two equal draws. Expected about once in some thousand runs.

## Fix
The number is the clock in microseconds, in the ten digits the column allows; two INSERTs cannot get the same one. No probe, role or
expected error is changed.

## Left open (owner of the suite)
Two other fixture rows are random in a small range and can meet the same way, in the positive controls: the year of `task_counters`
(1 in 7,999 for each control) and the version of `custody_undertakings` (1 in 90,000). Read from the code, not seen in CI.
