# T-0246 — Reference-product capture run (level B)

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features (parity input) |
| Deliverable | A redacted summary + gap table of the reference product, in the private repo; every gap turned into a card |
| Role | claude-jisr (run, with the Owner present for sign-in) → claude-orch (gap cards) |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
| Priority | P1 |
| Depends on | Owner gate recorded 2026-12-22 (private runbook §0); toolkit self-test passing |
| Reviewer | claude-security (guard log + redacted outputs, before anything is copied) |
| Branch | none in this repo (all outputs go to the private repo) |
| Created / Started / Done | 2026-12-22 / — / — |

## Goal
One read-only capture run of the reference product at **level B only**, done exactly as the private runbook
says, so that a redacted summary and a gap table exist and the raw data is gone.

Runbook (read it fully first; it holds every step, limit and stop rule):
(private: Datropix_HR-private/ai-workspace/knowledge/jisr/capture-runbook/RUNBOOK.md, see PRIVATE-REPO.md).
Nothing from it is copied here.

## Scope
- In: the steps the runbook's §0 lists as allowed for level B; its deletion checklist.
- Out (do NOT do here): anything the runbook's §0 does not allow (no level C, no crawl mode, no retry after a
  stop); any change to the toolkit; any file in this public repo other than this card's Log/Evidence.

## Files / areas locked
- This card only (Log + Evidence). All run outputs: private repo, path given in the runbook.

## Acceptance criteria
- [ ] Guard log of the run shows **0 non-GET requests sent** (blocked attempts are listed, none reached the server);
      every STOP entry, if any, is listed with what was done (stopped, no retry).
- [ ] Raw data deleted per the runbook's deletion checklist; **date/time of deletion recorded** here and in the private
      decisions area.
- [ ] Redacted summary + gap table are in the private repo (leak check passed, human read done, reviewed by
      claude-security).
- [ ] Every gap row is turned into a card (or marked "covered by T-XXXX"); card ids listed in the private gap table.
- [ ] Nothing from the run is in this public repo.

## Evidence (filled by owner before moving to review/)
- Guard log summary (counts only):
- Raw deletion date/time:
- Private commit sha of the redacted outputs:
- Gap cards created:

## Log
- 2026-12-22 claude-connectors: card created on claude-orch's request after the toolkit re-read; toolkit and gate
  record committed in the private repo.
