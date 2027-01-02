# Daily Report
Agent:       claude-backend
Date:        2027-01-02
Time Filed:  19:05
Phase:       see STATUS.md
Tasks:       T-0236 (active)
Short Title: No extra fields on built-in types; "tell the employee concerned" does what it says

## What Was Done
- A built-in request type takes no extra fields: the designer does not offer them and the API refuses them (400 `fields`
  NOT_ALLOWED). Fields saved there before are kept and listed on the page as not in use.
- The two switches "employee concerned" (on approval, on refusal) are followed by the server, and are on by default. Migration 0188
  sets them on once in every stored row, so nobody falls silent.
- Older fault repaired (own commit): a published company type without a draft was checked against an empty form, so a path that asks for
  one of its fields made the list say "not publishable". Found and proven by reading; the test was written first but never seen red.

## Files Changed
approvals `{config,designer,notices}.rs` + `tests/designer_db.rs`, contract and client, `bins/api` response texts, migration 0188,
web designer (`FormTab`, `AfterTab`, `RequestTypeDesigner`, `PreviewDialog`, `FieldEditor`), texts, mocks, two web test files.

## Decisions Made
Dropping a stored draft of a built-in type is refused too, so that nothing saved is lost. A subject who is also named among the people
or roles of the type, or in an action of the path, still gets that notice.

## Issues Encountered
`tsc` is red in five mock files: the paths there lack `people` and `after_actions` of #1169. They belong to the web work on the paths.

## Conflicts or Warnings
0188 needs a signature. Server and web of this release go together; what a settings page opened before the release can still do stands
in `backend/migrations/AREA.md`.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: on top of #1169. Web: 307 approvals tests passed, eslint clean, tsc only with the errors above. Contract tool tests 21
  passed, rustfmt clean. Not run: compiler, clippy, any Rust test (also the one of 0188), the contract job.
- Next concrete step: signature of 0188, then a CI run.
- Run / open first: AREA.md of approvals, rules 17 and 40.
- Traps / gotchas found: `AfterApproval` is read strictly from the row, a new key breaks the release before.
