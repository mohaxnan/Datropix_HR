# 2027-01-02 claude-backend: fourth server batch (T-0290)

Branch `task/T-0290-fourth-server-batch`.

| Order | Part | Commit joined | Migrations |
|---|---|---|---|
| base | #1165, third server batch | f12386cfa4a3a31fb883d03252f487df9d032c23 | 0175 to 0181 |
| 1 | T-0299 violations | 78c2865b6a7f6b5c8db4fc93a8b01e6603b0f379 | 0182, 0185, 0186 |
| 2 | #1176 changes of an approved leave (T-0153) | 6db9ba308ab2107c8cb757785b9b76819d675404 | 0184 |
| 3 | #1171 transfers (T-0261) | 99c0739c83c329b1e93502d832b71a05d79d9c93 | 0187 |
| 4 | #1170 excuse policy (T-0237) | dc76fd55ae953dda65801c99c4c7c697ec57cb91 | none |
| 5 | #1168, #1169, #1180 paths and type switches (T-0236) | f8a7c9fd08ae15d575fa1cdbd92f2278c25b94ef | 0183, 0188 |

Parts 3 and 4 had no conflict.

## Resolved by hand: read these

With T-0299 (1)
- `approvals/src/kinds.rs`: the ticket request says `subject_told: true`.
- `approvals/src/overview.rs`: the new count by status leaves out, like the list, requests whose subject must not know of them (three binds were missing).
- `approvals/src/remind.rs`: a reminder by such a subject is a 404; `untold_subject` is `pub(crate)`.
- `payroll/src/inputs.rs`: both lists of `NO_INPUT_ACTIONS`, 72 entries.

With leave changes (2)
- `approvals/src/kinds.rs`: the leave change says `subject_told: true`.
- `bins/worker/src/main.rs`: `wired_kinds` has 18 entries; `alerts/src/kinds.rs`: `NotificationKind::ALL` has 68.
- `bins/api/tests/permission_matrix.rs`: the fixtures of both sides.

With paths and switches (5)
- `bins/api/src/routes/approvals.rs`, `approvals/src/lib.rs`: both builders and both fields (`chain_parts`, `last_approvals`).
- `approvals/src/config.rs`: `requests_wait_on` stays, and the comment of `fill_people` of T-0236.
- `approvals/src/notices.rs`, `approvals/src/after_actions.rs`: a kind its subject must not know of never tells him, whatever the switch of the type, a role, a named person or an action of the path says (`may_know`). For all other kinds the switch of the company decides, as in #1180. `after_actions.rs` had no text conflict; the rule was added there.

Notebook and `AREA.md` files: both sides.

## Checked
- Migrations 0001 to 0188 without a gap or a double number; the hashes of 0182 to 0188 are the signed ones. rustfmt on the changed files of each join, contract tool tests 21 passed, client regenerated without a difference.
- Scripts compared signatures, structs and array lengths across the sides. Nothing was compiled and no Rust test was run (disk).

## HANDOFF
- Main b905bb347 is not joined: its conflicts are in web files and cards only, `PathsTab.tsx` among them, and belong with #1185.
- No test covers an action of a path, or a role it tells, on a violation report.
- Open: a task rule that gives a task to the subject of a request does so for a violation report too.
- NEXT: the web parts on the same branch, then CI; repair Rust from its log.
