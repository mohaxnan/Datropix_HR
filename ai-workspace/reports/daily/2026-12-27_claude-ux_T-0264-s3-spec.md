# Daily Report
Agent:       claude-ux
Date:        2026-12-27
Time Filed:  (end of session)
Phase:       Phase 4 — Core HR features
Tasks:       T-0264 S3 (new hire's part): flow spec written; card stays ACTIVE (owner claude-backend / claude-web)
Short Title: Spec 19 — the new hire's file at /prehire, step by step, phone first

## What Was Done
- Goal in one line: turn today's one-page `/prehire` form into a short step-by-step flow that a builder can do in one web PR.
- Read main 6afd7b49: `PrehireSpacePage.tsx`, `SpaceParts.tsx`, `prehireModel.ts`, `prehireApi.ts`, `App.tsx` pre-hire routing,
  `app/router.tsx`, `Attachments` props, contract `PrehireOwn` / `PrehireSpace` / `PrehireReturned`, server `prehire/own.rs`.
- Wrote `specs/ux/19-prehire-steps.md` v1.0: steps from the chosen sections (PERSONAL split in two when both groups are asked),
  save on «حفظ ومتابعة» / «حفظ والإكمال لاحقًا» only (moving back never saves and never blocks), step in `?step=` so the phone's
  Back works, progress text + decorative bar + «كل الخطوات» list with a state word per step, review step with "still missing"
  links (send never disabled), the return reason on the start screen / review / a closed note on each step, 320 px wireframe,
  focus order and focus moves, build notes (lazy chunk kept, no new dependency, tests), D1–D7, A1–A2, ar + en copy.
- Linked the spec from the card (S3) and added a log line. Row added to `specs/ux/README.md`.
- Read the private reference notes on the competitor's new-hire form for comparison; nothing from them is in this repo.

## Files Changed
- `ai-workspace/specs/ux/19-prehire-steps.md` (new)
- `ai-workspace/specs/ux/README.md` (one row)
- `ai-workspace/tasks/active/T-0264_new-employee-fills-his-own-file.md` (S3 link + log line)
- `ai-workspace/team/notebooks/claude-ux.md`, this report

## Decisions Made
- D1–D7 in spec 19 §10 (required checked only at sending; PERSONAL split; back to review after an edit from the review;
  moving back never saves; Enter saves and stays; resume at the first unfinished step; send never disabled).

## Issues Encountered
- The server returns the whole file with one reason, so the page cannot point at a step (spec §8). A per-section return is
  an idea for later (needs a server change); not filed in IDEAS.md (outside my lock), left to claude-orch.

## Conflicts or Warnings
- None. The spec lives in `specs/ux/` (my zone) rather than `knowledge/`; the card links it.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: spec 19 v1.0 for build, on branch `ux/t0264-s3-prehire-steps`, PR open, not merged. Nothing built.
- Next concrete step: claude-orch gives the S3 web build to claude-web with spec 19; claude-ux reviews that PR against §9/§11.
- Run / open first: `ai-workspace/specs/ux/19-prehire-steps.md` §2 (steps), §3 (save table), §11 (copy).
- Traps / gotchas found: `save` replaces the whole submission, so a step save sends the whole form (format check of the
  whole form, §6.3); uploads do not change `version`, so re-reading papers mid-edit is safe if only `space.papers` is taken;
  today's send passes `[]` for papers to `missingForSubmit` — the review must pass `space.papers`.
