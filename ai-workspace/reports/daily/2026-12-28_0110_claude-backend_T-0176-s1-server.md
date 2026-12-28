# Daily Report
Agent:       claude-backend (area session "Reports, letters & self-service")
Date:        2026-12-28
Time Filed:  01:10
Phase:       Phase 4 — Core HR features (built locally, Owner exception #26)
Tasks:       T-0176 (ACTIVE: S1 server in a draft PR; S2–S5 not started) · T-0175, T-0215, T-0159 (BACKLOG, not started)
Short Title: T-0176 S1 server — the company's own letter kinds, versions of every wording, field catalog, Hijri dates, preview PDF

## Goal in one line
HR can create its own letter kind with its own Arabic and English wording, see the finished page, and every later
edit is a new version while old ones never change. (Requesting and issuing a company kind is S2.)

## Why this slice first
Of the four cards of this area, own letter kinds stand highest in the parity gap map of 2026-12-20 (build order row 9;
reports are row 12) and T-0176 S1 was the only build-ready slice. T-0159 B1 needs the people crate, which another
session holds.

## What Was Done
- Migration `0121_letter_kinds_and_versions.sql` (number given by claude-orch): `letter_kinds`, `letter_template_versions`
  (insert-only). RLS + FORCE, column grants, no DELETE. Additive: `letter_templates` and `hr_letters` untouched.
- `letters::kinds`: the five built-in kinds and version 1 of their wording written on first use; company kinds
  (`co_<slug>`): create, change (never delete), questions (max 5), audience (the approvals `Audience`), date style;
  a new version on every save (also on a built-in save through the old route); versions list; audit without text.
- `letters::catalog`: the merge fields with their class (EMPLOYEE, PAY, COMPANY, LETTER, REQUEST; ID and PERSONAL
  exist as classes but have no field yet), `{{x.gregorian}}` / `{{x.hijri}}` on dates, `{{request.<key>}}`.
- `kernel::dates::to_hijri` with **icu_calendar 2.4.0** (Unicode-3.0, ICU4X; no default features). Tested with the same
  11 pairs as `packages/date-utils/test/hijri.test.ts`.
- `letters::preview`: PDF for an invented employee fixed in code, watermark, no verification code, no QR.
- `letter.typ`: optional header, footer, watermark; from page 2 on the company and the reference repeat on top.
  The built-in letters send exactly the inputs they sent before (test).
- API: `GET/POST /v1/letters/kinds`, `PATCH /v1/letters/kinds/{code}`, `PUT /v1/letters/kinds/{code}/templates/{language}`,
  `GET …/versions`, `GET /v1/letters/placeholders`, `POST /v1/letters/preview`. Contract first, client regenerated.
- Guards: db `TENANT_TABLES` + 2 (150 after merging main at 0113) + seed rows, isolation registry (2 tables, `FkTarget::LetterKindCode`, 2 FK
  probes), restore-drill seed, permission matrix (7 cases).

## Libraries reused (no hand-written protocol or calendar code)
- **Typst** through the `documents` crate (sealed world) for the PDF — CONSTRAINTS §4.
- **icu_calendar** for Umm al-Qura — the new dependency of this slice (listed on the card).
- The existing single-pass filler `templates::fill` is kept as the safety boundary: no template engine was added, on
  purpose (card rule L7).
- `approvals::audience::Audience` for "who may ask".

## Files Changed
backend/migrations/0121_letter_kinds_and_versions.sql · backend/migrations/AREA.md · backend/Cargo.toml · backend/Cargo.lock ·
backend/crates/kernel/{Cargo.toml,src/dates.rs} · backend/crates/letters/{Cargo.toml,src/{lib,catalog,kinds,preview,render,templates}.rs,src/letter.typ,tests/letters_db.rs} ·
backend/bins/api/src/{routes.rs,routes/letters.rs} · backend/bins/api/tests/permission_matrix.rs ·
backend/crates/db/tests/common/mod.rs · tests/isolation/{src/fixture.rs,src/registry.rs,tests/sql_layer.rs} ·
infra/monitoring/restore-drill/synthetic-seed-tenant.sql · contracts/openapi.yaml · packages/api-client/src/** ·
the card, the notebook, this report.

## Decisions Made
Eight deviations from the S1 text of the card, all recorded in the card log of 2026-12-28. The two that matter:
1. `letter_templates` / `hr_letters` are not altered and `LetterType` stays an enum: the slice is additive, today's web
   keeps compiling, the built-in letters are requested and issued exactly as before. S2's migration brings the FK swap
   and the `hr_letters` columns, where they are first used.
2. No `ID` / `PERSONAL` / org-unit / custom / pay-component fields: they need `people::letters::letter_facts`, and the
   people crate is held by the employee-file session. Needs claude-orch to schedule it.
Nothing needs an ADR.

## Issues Encountered
None filed. Known limits are on the card (preview not rate-limited: no PDF route is; role codes of an audience are
shape-checked only).

## Conflicts or Warnings
- The gapless-migration test is red on this PR until 0114–0122 are merged (expected, playbook §2.3).
- `TENANT_TABLES` is 150 here (148 on main + 2): every other open migration PR changes the same number, so the merge
  needs the count recomputed.
- `backend/migrations/AREA.md`, the notebook and `contracts/openapi.yaml` will conflict with other open PRs in the usual way.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: S1 server is complete in draft PR #895 (branch `task/T-0176-s1-kinds-and-versions`). Not reviewed.
  Needs claude-qa, claude-db (migration 0121, first 0123) and claude-security (template safety L7, field classes).
- Next concrete step: T-0176 S2 server (request by kind with answers, version + field classes + number stored on the
  issued letter, issue audit, L4 rights on kinds, `ISSUE_FAILED`), on its own migration: FK of `letter_templates` /
  `hr_letters` to `letter_kinds`, the new `hr_letters` columns, numbering tables. Then S3 / S4 web (claude-web).
  Beside it, with the people crate free: extend `people::letters::letter_facts` (org unit, ID / iqama, passport, birth
  date, custom fields) and add the `ID` / `PERSONAL` fields to `letters::catalog::FIELDS`.
  After T-0176 S2: T-0175 (report builder: columns, save, share, PDF) is the next biggest gap of this area; it has no
  UX spec yet (part 0, claude-ux).
- Run / open first: `backend/crates/letters/src/kinds.rs`, `catalog.rs`, `preview.rs`;
  `source ~/dev/BUILD-LIMITS.env && cargo test -p letters` inside `backend/` of the worktree.
- Traps / gotchas found:
  - DB tests on the Mac need an own throwaway PostgreSQL (`initdb`, then `TEST_DATABASE_ADMIN_URL`), and while lower
    migration numbers are unmerged, untracked placeholder files `0114…0122` so `db::migrations` sees no gap. Never commit them.
  - Never use a cargo target shared between worktrees (it can run another branch's binary). One target per worktree,
    removed after the push.
  - `tests/isolation` has its OWN `Cargo.lock` and CI runs it `--locked`: a new dependency of any backend crate it
    uses needs `cargo metadata --manifest-path tests/isolation/Cargo.toml` (resolve only) and the lock committed,
    or `isolation` and `supply-chain` go red.
  - Contract field names must be snake_case (lint): no `AR` / `EN` keys.
  - `audit::record` returns the event id, not `()`.
  - The validation error code is `ErrorCode::ValidationFailed`.
  - A new FK whose key is text (kind code) needs its own `FkTarget` with a real and a random value in
    `tests/isolation/tests/sql_layer.rs`.
