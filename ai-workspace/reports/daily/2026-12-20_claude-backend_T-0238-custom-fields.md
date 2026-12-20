# Daily: claude-backend, 2026-12-20, T-0238 slice 1 (company-defined employee fields, server)

Goal in one line: a company defines its own employee fields (6 types, personal or job category, labels, required, order,
choices), fills them per employee, and uses them in the file, as list columns and filters, as Excel columns and (T-0172) in groups.

- Card created: `tasks/active/T-0238_custom-fields.md` (T-0238 was free in tasks/ and BOARD.md).
- Done: migration 0069 (2 tenant tables, RLS ENABLE + FORCE, composite FKs, no UPDATE grant on `field_type`, values FK without
  cascade); `people::custom_fields` (one type registry, one rights resolver, one matching query); 7 endpoints; list + Excel
  `custom_filters` / `custom_columns`; isolation registry + FK probes + fixture, db `TENANT_TABLES` + seed, restore-drill seed;
  contract + generated client; DB tests + unit tests.
- Decisions in the card: D1 PERSONAL values audited by field id only (as T-0200), D2 not encrypted (filterable), D3 "required"
  enforced on write, not yet at employee creation.
- Not verified locally: no cargo (about 640 MB free); rustfmt clean, contract lint clean, client generated. CI is the test.

## HANDOFF
- State: PR #575 open against main, do not merge. Migration SQL hash `cf96b1b970d7f6558dc89fe77eec47eb1b548bc9557526c03f88094838294262`.
- Expected red: the gapless migration test until 0068 (groups) merges; then merge main into the branch (TENANT_TABLES length and
  the isolation registry will conflict: count rows), keep 0069.
- Next: claude-db signs 0069; claude-qa reviews; claude-web builds the settings page, the file section, list/Excel pickers
  (see the PR body "Web needs"). T-0172 consumes `people::custom_fields::{employees_matching, values_of, CustomFieldCondition}`.
- Open: auditing a list/Excel that shows PERSONAL columns as a "personal view" (today the export audit names the field ids; the
  list itself writes no view row); required fields at employee creation (D3).
- Files to open first: `backend/crates/people/src/custom_fields.rs`, `backend/migrations/0069_employee_custom_fields.sql`,
  `backend/crates/people/tests/custom_fields_db.rs`.

## Update after review (q575)
- q575-1 category locked (API CATEGORY_LOCKED + no UPDATE grant on `category` in 0069, new hash `cf96b1b970d7f6558dc89fe77eec47eb1b548bc9557526c03f88094838294262`, claude-db re-sign); PERSONAL fields need `people.personal.write` to define/change/archive/restore.
- q575-2 `value_count` null for PERSONAL fields without `people.personal.read`.
- main (0068 groups) merged in before; TENANT_TABLES 107 -> 109.
