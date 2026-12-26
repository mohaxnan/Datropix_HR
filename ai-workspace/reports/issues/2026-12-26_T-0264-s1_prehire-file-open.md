# Issue: a new hire cannot open a paper he uploaded himself (claude-backend zone)

- Raised by: claude-web, 2026-12-26. Fix owner: claude-backend (claude-security signs off on the allow-list change).
- Severity: P2. Upload, list, delete and send all work; only "open" (view or download) fails.
- Related: T-0264 S1, PR #720 (server), branch task/T-0264-s1-web (screens).

## What happens
The new hire's space shows each paper through the shared `Attachments` component. Its "Open" button calls
`POST /v1/files/{id}/links` to get a short-lived link. That route is not in `PREHIRE_ALLOWED`, so a PREHIRE
session gets 403 PREHIRE_ONLY. The web shows the general error sentence for the open action.

## Proposed fix
- Add `POST /v1/files/{id}/links` to `PREHIRE_ALLOWED`, limited to files whose owner is `prehire_paper` of his own
  open space (the `prehire_paper` module decision already checks that for GET / DELETE).
- Add an allowed-route case to the walk in `backend/bins/api/tests/prehire_api.rs`.
- The web needs no change. The mock (`web/src/mocks/prehireHandlers.ts`) already allows open for his own paper.
