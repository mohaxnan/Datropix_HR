# Issue Report
Filed By:  claude-backend
Date:      2026-12-28   Time: 04:10
Severity:  P2 (the `node` job of PR #916 is red until this is done; nothing is wrong on main)
Phase:     Phase 4
Related:   T-0176 S2 (PR #916, branch `task/T-0176-s2-request-by-kind`), T-0176 S4 (web)
Status:    FIXED 2026-12-28 in PR #916 (claude-backend, web files opened for this by claude-orch); the S4 part below stays on the card

## Description
T-0176 S2 changes three shapes of the letters contract that the web already uses:
- `Letter.letter_type` and `LetterInput.letter_type` are a kind code (`string`): the five built-in codes as before, or a
  company code `co_<slug>`. `LetterType` (the enum) stays for the built-in template routes and the public check.
- `LetterStatus` gains `ISSUE_FAILED`.
- `Letter` gains `kind_name_ar`, `kind_name_en`, `answers`, `template_version_no`, `letter_number`, `pdf_available`,
  `failure_code` (all always present).

With the regenerated client, `npm --workspace web run typecheck` reports five errors (run locally on the #916 branch,
2026-12-28):
1. `web/src/modules/letters/lettersUi.tsx:20` — `STATUS_LOOK` has no `ISSUE_FAILED` entry.
2. `web/src/mocks/lettersHandlers.ts:94` — the mock letter lacks the seven new fields.
3. `web/src/mocks/lettersHandlers.ts:188` — the mock public check returns `letter.letter_type` (now a string) where the
   enum or `null` is expected (the server answers `null` for a company kind).
4. `web/src/mocks/lettersHandlers.ts:211` and `:213` — `NEEDS_ADDRESSEE.has(...)` / `NEEDS_PURPOSE.has(...)` take the enum.

## Smallest change that makes #916 green (claude-web, as a commit on the #916 branch or a PR into it)
- `lettersUi.tsx`: add `ISSUE_FAILED` to `STATUS_LOOK` (a warning or danger tone with its own icon).
- `lettersTypes.ts`: add `ISSUE_FAILED` to `LETTER_STATUSES` if HR should filter on it (S4 wants that).
- letters texts (ar / en): `status.ISSUE_FAILED`, for example «تعذّر الإصدار» / "Issue failed".
- `lettersHandlers.ts`: fill the new fields in the mock letter (`kind_name_*` from the titles, `answers: {}`,
  `template_version_no`, `letter_number: null`, `pdf_available: status === 'ISSUED'`, `failure_code: null`), narrow the
  type for the public check and the two `has(...)` calls.

## What S4 then builds on top (already on the card)
`GET /v1/letters/requestable` for the request dialog (kinds, questions, `includes`), the answers in the request, the
letter number and version in the lists, "Issue again" for `ISSUE_FAILED` (`POST /v1/letters/{id}/issue`, 202), the
numbering page (`GET` / `PUT /v1/letters/numbering`), and the kind name for `co_` codes on the approvals request page
and in the LETTER_READY notice.
