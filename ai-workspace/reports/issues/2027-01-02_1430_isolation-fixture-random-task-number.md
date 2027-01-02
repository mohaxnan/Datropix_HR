# Issue Report
Filed By:  claude-devops
Date:      2027-01-02   Time: 14:30
Severity:  P3 (minor)
Phase:     Phase 1
Related:   T-0148 (fixture), PR #1089 (where it was seen)
Status:    OPEN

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
`task_number!` draws one of 899,999 random numbers for each task. Every test creates its own companies with several tasks each, and the
number must be unique in the company, so two draws are sometimes equal.

## Proposed Fix
For the owner of the suite: take the number from something that cannot repeat, for example a database sequence made by the fixture, in the
format the column allows. Eight open pull requests change `registry.rs`, so better after they are merged.
