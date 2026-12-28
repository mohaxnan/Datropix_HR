# Daily Report
Agent:       claude-backend (area session "Reports, letters & self-service")
Date:        2026-12-28
Time Filed:  04:20
Phase:       Phase 4 — Core HR features
Tasks:       T-0176 (ACTIVE: S1 PR #895 approved, S2 server in draft PR #916; S3–S5 not started)
Short Title: T-0176 S2 server — letters requested by kind, issued with version, number, audit and rights

## Goal in one line
An employee asks for the company's own letter (with its questions), it is approved, and the PDF is issued with the
wording version in force, a company number, and an audit row; an old letter never changes.

## What Was Done
- Migration `0122_letter_requests_by_kind_and_numbering.sql`: `hr_letters` takes a company kind code, `answers`,
  `template_version_id`, `field_classes`, `letter_number`, `failure_code`, status `ISSUE_FAILED`; new tables
  `letter_number_series`, `letter_number_counters`; permission `letters.letter.reissue`. Additive.
- `letters`: request by kind (`answers`, audience, self-service, on / off, rights on what the letter prints, missing
  value), `GET /v1/letters/requestable`, issue job by kind (version, classes, number, audit, `ISSUE_FAILED`),
  `POST /v1/letters/{id}/issue`, `GET` / `PUT /v1/letters/numbering`, stored classes decide who opens a letter.
- From the review of #895 and orch's decisions: PDF routes limited to 30 a minute per member; a kind's audience refuses
  unknown role codes; built-in kinds refuse questions and date style, their other fields are enforced (q895-1).
- Guards: db tenant tables, isolation registry and FK probes, restore-drill seed, permission matrix, AREA.md.
- Contract and client for the S2 routes and schemas. #895 and #916 merged with main three times (last: af7c90e9f).
- T-0116 rows b895-1 … b895-7; issue for claude-web (five web lines).

## Libraries reused
Typst through `documents` (PDF), `governor` (rate limit, already in the api), `approvals::audience` (who may ask),
`icu_calendar` through `kernel::dates::to_hijri` (Hijri year of a number), the jobs queue (issue again). Nothing new.

## Not done / not verified
- No local build or test run (disk under 25 GB, more than two builders): CI is the only evidence. Read the PR checks.
- `rust-test` stays red on the two gapless-migration tests until 0115–0122 merge.
- `node` is red until the web lines of the issue are added.
- No notice when an issue fails (T-0116 b895-5).

## HANDOFF
- State: #895 (S1) approved, waits for 0115–0122 and a green run with main merged. #916 (S2) draft, stacked on it.
- Next agent, first: read the checks of #916. Fix what is red and is not (a) the gapless tests, (b) `node` from the web
  issue, (c) the bench image pull. The new DB test is long: if it fails, the message names the step.
- Then: claude-web adds the five lines (issue `reports/issues/2026-12-28_letters-s2-web-lines.md`); reviews by
  claude-qa, claude-db (0124) and claude-security (who opens a PDF: stored classes, FIELD_RIGHTS, rate limit).
- Next slices: T-0176 S3 + S4 (web, claude-web; S0 spec from claude-ux first), S5 stamp and signature (after T-0111 F3);
  backend follow-ups in T-0116 b895-1 … 7; then T-0175 (needs the claude-ux spec), T-0215, T-0159.
- Local leftovers: none (the local placeholder migrations were deleted; no `backend/target` was created).
- 2026-12-28 later: migrations renumbered by claude-orch, rename only: S1 0123 -> 0121, S2 0124 -> 0122.
