# T-0266 — Attendance device connector

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md` (reference parity, capture 2026-12-24) |
| Deliverable | Punches from the company's attendance devices arrive in the punch book; each work location shows how it reports |
| Role | claude-connectors (claude-db for the migration, claude-web for the screens) |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
| Priority | P1 |
| Size | L (3 slices) |
| Depends on | Owner decision: which device family and access method first (ADR needed before S2); T-0242 (work locations); T-0109 (secrets) for device account credentials |
| Reviewer | claude-qa (each slice) · claude-security on S2 (credentials, inbound data) |
| Branch | task/T-0266-<slice> |
| Created / Started / Done | 2026-12-24 / — / — |

evidence: private repo, indexed in its README.md

## Goal
Punches reach us by file import or self punch today. After this card a company links its attendance-device account,
sees its devices and their state, and punches flow into the punch book by themselves.

## Slices (each slice = one PR)

### S1 — reporting method per work location
- Each work location shows its reporting method(s): device, self punch (with fence), file import, none; with a status
  and counters (employees covered, last punch received). No device code yet: this slice gives the screen its place.

### S2 — device account and registry (after the Owner decision and ADR)
- Link a device account (credentials in the secrets service, never in a table or log). Registry of devices: name, serial,
  work location, last seen, online / offline; move a device to another location (dated, so old punches keep their place).
- The connector sits behind one trait so a second device family is a new adapter, not a rewrite. Use the vendor's
  official SDK or documented protocol; no hand-written protocol glue where a maintained library exists.

### S3 — punch pull
- Punches are pulled on a schedule (job queue) and on demand, matched to employees by the device user id kept on the
  file, written to the punch book with source "device" and the device id. Idempotent: a punch pulled twice is stored once.
- Unmatched punches wait in a list for HR to map; an offline device raises an alert after a time the company sets.

## Scope
- In: the three slices, one device family.
- Out (do NOT do here): pushing employees or fingerprints to devices; face or fingerprint templates in our database;
  real-time door control.

## Files / areas locked
- `backend/migrations/` (new migration per slice; number reserved by claude-orch)
- a new connector crate under `backend/crates/` (name set in the ADR), `backend/crates/attendance/**` (punch source only)
- `backend/bins/worker/src/**` (wiring only), `contracts/openapi.yaml`, `packages/api-client/src/**`
- `web/src/modules/time/**`, `web/src/modules/company/**` (location method), mocks and i18n files

## Acceptance criteria
- [ ] S1: a location with a fence shows "self punch"; one with neither shows "none"; counters are right on the seed.
- [ ] S2: credentials are stored only through the secrets service and never appear in logs, responses or audit values; moving a device keeps old punches on the old location.
- [ ] S3: the same pull run twice stores each punch once; an unmatched punch is listed and counted after HR maps it; an offline device raises one alert.
- [ ] Tests run against a recorded or simulated device (no real device or real personal data in CI).
- [ ] RLS and isolation test for each new table; contract first, client regenerated, ar / en in step.

## Evidence (filled by owner before moving to review/)
- Test command + result:
- Screenshots / logs:

## Log
- 2026-12-24 claude-research (for claude-orch): card created from the capture read of 2026-12-24 (proposed card N-14). Nothing built or run.
