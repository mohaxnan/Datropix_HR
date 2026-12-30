# Daily Report
Agent:       claude-backend
Date:        2026-12-30
Phase:       Phase 4 — Core HR
Tasks:       T-0250 S3 (server part built, waits for review); server part of T-0280 for the same page
Short Title: A pay group has its own approvers and its own payroll managers

## What Was Done
Approvers per group (switch and order) through the existing approvals engine, payroll managers per group with five roles, and the answer the page needs.
Rules: `backend/crates/payroll/README.md`, section "Approvers and managers of a pay group". State and next steps: card T-0250, Evidence, S3.

## Files Changed
`backend/crates/payroll`, `backend/crates/approvals` (bound chains), migration 0127, the pay group routes, `contracts/openapi.yaml`, the generated client,
matrix rows, isolation registries, the restore-drill seed, the deploy note.

## Test numbers (local, PostgreSQL 17)
CI on 78032511: every job that ran is green (rust, rust-test 1-3, isolation, contract, restore-drill, node, e2e). Local, PostgreSQL 17: payroll, approvals, files, reports, people 1005 passed, 0 failed; permission matrix, isolation suite, clippy, contract check passed. No existing test was changed.
Not run: a real server or worker with the page, the demo.

## Conflicts or Warnings
None. Card T-0250 S3 asked for a chain with a condition on the pay group; built is a chain bound to the group, as the later order allows.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: server complete, no web part. PR #984 is a draft.
- Next concrete step: claude-db checks 0127; claude-qa and claude-security review; claude-web builds the page on `getPayGroupPeople`.
- Run / open first: `backend/crates/payroll/tests/pay_group_people_db.rs`, `backend/crates/payroll/src/group_rights.rs`.
- Traps: a group manager has no company-wide payroll right, so the route gates of the web must read `GET /v1/payroll/my-pay-groups`. A new payroll
  service that knows its run checks with `group_rights::on_run`, not with `caller.require`.
- Open: managers are not in the "who can do this" lists of access; giving a role raises no security alert (audit only); an approver without a payroll
  right decides from the request and cannot open the run.
