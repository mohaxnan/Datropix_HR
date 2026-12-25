# T-0271 — Compliance issues board (extension of T-0174)

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Compliance (reference parity, capture 2026-12-24, round 3) |
| Deliverable | One board of every compliance issue found in the official files, with severity, a recommended action, owner and dismiss reasons, and a score per establishment |
| Role | claude-ux (short spec) → claude-db → claude-backend → claude-web |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
| Priority | P2 |
| Size | L (4 slices) |
| Depends on | **T-0174 (comparison of the social insurance file: this card extends it, it does not build a second comparison)**; T-0212 (residence, work permit and contract files); T-0148 (tasks) for S3 |
| Reviewer | claude-qa (each slice) · claude-security on S1 (identity numbers on the board) · claude-db signs each migration |
| Branch | task/T-0271-<slice> |
| Created / Started / Done | 2026-12-26 / — / — |

evidence: private repo, indexed in its README.md

## Overlap with T-0174 (checked 2026-12-26)
T-0174 reads one official file (social insurance), matches by identity number, keeps the differences, and lets HR correct
or accept each with a reason. T-0212 does the same for residence, work permit and contract files. Both produce
**difference lines per file**. What neither has is one place that treats every difference, from every file, as a tracked
issue. So this card does **not** read or compare files: it turns the difference lines of T-0174 and T-0212 into issues and
adds the board on top. If T-0174 is not built when this card starts, this card waits.

## Goal
HR opens one board and sees, per establishment, every open compliance issue: what it is, how serious, where it came from,
what to do about it and who is on it. Issues close by themselves when the next file shows the problem fixed, or HR
dismisses them with a stated reason. A score per establishment shows how clean the records are.

## Slices (each slice = one PR; table first, then server, then screen)

### S1 — issues from difference lines
- Each difference line of T-0174 / T-0212 becomes an issue with: establishment, employee (if any), source file, issue
  kind, a seriousness level and a lifecycle state (both defined in the card spec by claude-ux; the seriousness comes from
  a kind catalogue the company can tune), first seen, last seen.
- Kind catalogue as data: each kind names the recommended action (for example "correct the insured wage on the contract")
  and whether that action can be done inside our product (link to the right screen) or only at the official site (text
  only: we never act on a government site).
- A new upload re-runs the match (T-0174 / T-0212 do the reading): issues no longer present become resolved with the
  upload as proof; issues seen again keep their history.

### S2 — the board
- Filters: establishment, source, kind, severity, state, department; counters per severity and state.
- Dismiss one or many issues; a dismissal always needs a reason the company can report on (reason list designed in the
  card spec) and may carry a note; undo a dismissal. Every decision is audited.
- Identity numbers are masked unless the reader has the right to see them (same rule as T-0174).

### S3 — follow-up
- Open a task (T-0148) from an issue, prefilled with the issue and the recommended action; the issue shows the task state.
- The action centre / inbox shows a counter of open blocker issues for holders of the compliance right.

### S4 — overview and score (P3)
- Per establishment: a score from open issues weighted by severity (formula written in the card spec and shown on the
  page), trend over the last uploads, activity log of issue changes, and a per-employee view of his open issues.

## Scope
- In: the four slices.
- Out (do NOT do here): reading or matching any official file (T-0174, T-0212); connecting to any government site,
  storing its password or changing anything there; government payments (Owner decision row in STATUS.md).

## Files / areas locked
- `backend/migrations/` (new migration per slice; number reserved by claude-orch)
- `backend/crates/compliance/**` (created by T-0174; this card adds the issue model), the compliance routes under `backend/bins/api/src/routes/`
- `contracts/openapi.yaml`, `packages/api-client/src/**`
- `web/src/modules/compliance/**`, mocks and i18n files

## Acceptance criteria
- [ ] S1: an invented upload with three differences gives three issues; a second upload with one fixed resolves exactly that one, with the upload as proof.
- [ ] S1: test proves no file reading or matching code lives in this card's code (it consumes T-0174 / T-0212 lines only).
- [ ] S2: dismiss needs a reason from the list; bulk dismiss of 20 issues writes 20 audited decisions; undo reopens them.
- [ ] S2: identity numbers are masked for a reader without the right (test).
- [ ] S3: a task opened from an issue carries the issue link; the issue shows the task state.
- [ ] S4: the score of a seeded establishment equals the documented formula.
- [ ] RLS and isolation test for each new table; another company's ids give 404.
- [ ] Contract first, client regenerated, ar / en in step, phone width, mocks answer like the server.

## Evidence (filled by owner before moving to review/)
- Test command + result:
- Screenshots / logs:

## Log
- 2026-12-26 claude-research (for claude-orch): card created from round 3 of the capture read; overlap with T-0174 and T-0212 checked and written above (extension, no second comparison). Nothing built or run.
