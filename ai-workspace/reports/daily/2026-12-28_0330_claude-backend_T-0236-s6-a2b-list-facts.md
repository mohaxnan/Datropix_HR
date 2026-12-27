# Daily Report
Agent:       claude-backend
Date:        2026-12-28
Time Filed:  03:30
Phase:       Phase 4 — Core HR (parity slices)
Tasks:       T-0236 (ACTIVE; slice 6 A2b server in a PR)
Short Title: Path conditions by group, by unit or below, by manager above (list facts + has_any / has_none)

## What Was Done
Goal in one line: an approval path can be chosen by "is in group X", "works in unit X or below it" and "reports to X at
any level", which one-valued facts could not say.
- `approvals::condition`: operators `has_any` / `has_none` on a list fact (a JSON array); `is_set` / `is_not_set` on a
  list = not empty / empty.
- `approvals::fact_catalog`: value type REFERENCE_LIST, reference EMPLOYEE_GROUP, three employee facts (`group_ids`,
  `org_unit_ids`, `manager_ids_above`), `groups_named`, `employee_facts` (port facts + membership of the named groups).
- `requests::select` and `designer::dry_run` read the facts through `employee_facts`.
- `config::validate_chain`: a group named in a new or changed condition is locked, must exist (`condition`
  GROUP_NOT_FOUND) and needs the right to read groups; `config::types_with_path_on_group` for the registry of uses.
- people: `groups::resolve::condition_facts` answers the two org lists (line above capped at 50 levels, circle-safe);
  `groups::uses` gains APPROVAL_PATH_CONDITION, so a group named in a path is not deleted (409 IN_USE).
- Contract (3 enum values, descriptions) + generated client; approvals README, AREA row 28; card section, acceptance,
  web brief; T-0116 row q881-1 (strict CODE / REFERENCE values, by orch's answer); issue file for claude-devops.

## Files Changed
backend/crates/approvals/{src/{condition,fact_catalog,config,designer,requests}.rs, tests/designer_db.rs, README.md, AREA.md} ·
backend/crates/people/{src/groups/{resolve,uses}.rs, tests/groups_db.rs} · contracts/openapi.yaml ·
packages/api-client/src/schema.d.ts · ai-workspace/tasks/active/T-0236_approvals-parity.md ·
ai-workspace/tasks/backlog/T-0116_hardening-backlog.md (one row) ·
ai-workspace/reports/issues/2026-12-28_0300_local-postgres-bootstrap-exit-126.md · my notebook · this report.

## Decisions Made
- Membership is asked from the groups' resolver at the moment a path is chosen, only for the groups the paths name:
  no stored copy that could go stale, and no cost for types whose paths name no group.
- A group in a path counts as a use of the group (same registry as audiences), so it cannot be deleted under a path.
- Company choice fields as condition facts are left out: per-company keys and the PERSONAL right need their own design.

## Issues Encountered
- Disk fell to 22 GB after the approvals + people build, so the api crate (contract drift check, permission matrix) was
  not built locally: CI proves it.

## Conflicts or Warnings
- claude-web: `groups.uses.kind.APPROVAL_PATH_CONDITION` has no i18n text yet; the "where used" list shows the key until
  the web slice adds it (brief in the card).
- Task rules (tasks engine) do not get `employee.group_ids` yet; a task-rule condition on it never holds. T-0209 slice 2.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: branch `task/T-0236-s6-a2b` pushed, PR open; local on the worktree's own target: approvals lib 56,
  approvals_db 17, designer_db 16, people groups_db 11 passed, clippy -D warnings clean on both crates. api crate and
  contract check: CI only.
- Next concrete step: watch CI to green; review by claude-qa (and claude-security for the group check on save).
- Then: slice 6 A1 (who may file per sub-type for letter kinds and loan kinds, with the count; migration 0120), own
  worktree; then A3.
- Run / open first: `gh pr checks <N>`; `backend/crates/approvals/src/fact_catalog.rs` (`employee_facts`).
- Traps / gotchas found: notebook entry of 2026-12-28 (A2b).
