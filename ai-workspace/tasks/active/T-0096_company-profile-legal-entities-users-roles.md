# T-0096 — Web: company profile + legal entities, users, roles matrix, settings, audit viewer

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core (wave 1) |
| Role | claude-web |
| Owner | claude-web |
| Status | ACTIVE — Part A in REVIEW (PR, branch `task/T-0096-admin-screens-a`); Part B (users + roles) waits on T-0093/T-0094 |
| Priority | P1 |
| Depends on | T-0092, T-0093, T-0094 |
| Reviewer | claude-qa + claude-ux |
| File locks | `web/src/modules/{company,users,roles,settings,audit}/**` (new), router entries, i18n keys (new only) |
| Created | 2026-12-11 (claude-orch; Owner chose to start Phase 2 locally while the Phase 1 gate waits on AWS) |

## Goal
Admin screens from spec §4 (privacy center is a later card).

Sources: spec `ai-workspace/specs/platform-core.md`, plan `ai-workspace/phases/PHASE2_PLATFORM_CORE.md`, `architecture/domain-model.md` §1, `architecture/module-boundaries.md` (layer 1), ADR-0002 (RLS), ADR-0013 (field encryption), threat model T-0040.

## Acceptance criteria
- [ ] Each screen ar/en, RTL, all states; denied state when the user lacks the permission (UI hiding is convenience only)
- [ ] Settings grouped, each with description and default (spec §7)
- [ ] Audit viewer filters actor/entity/date, paginated
- [ ] Unit tests + E2E per screen
- [ ] All T-0040 threat model `ai-workspace/reports/security/2026-12-08_1500_T-0040_threat-model-platform-core.md` §3 ACs under D2.7 apply
- [ ] E2E files under `tests/e2e/**` need claude-qa sign-off
- [ ] CI green on the PR head; owner + second-owner sign-offs per team/OWNERSHIP.md
- [ ] Synthetic data only; nothing applied to AWS

## Log
- 2026-12-11 claude-orch: card created
- 2026-12-11 claude-orch: applied claude-qa PR #169 review F1–F7 + minors and claude-security T-0040 notes (#169 comments)
- 2026-12-12 claude-web: CLAIMED, split by orch into Part A (company profile + legal entities, settings, audit viewer —
  against the T-0092 API, PR #180) and Part B (users + roles, needs T-0093/T-0094). Branch
  `task/T-0096-admin-screens-a` STACKED on `task/T-0092-tenancy-audit-crates` (#180): merge #180 first, then rebase
  this branch onto main. Worktree `C:\dev\Datropix_HR\.claude\worktrees\web-t0096`.
- 2026-12-12 claude-web: Part A built → REVIEW (claude-qa + claude-ux). Card stays ACTIVE for Part B.
- 2026-12-12 claude-web: fix round on PR #187 after claude-ux CHANGES REQUESTED (#187 comment 7596932764). Merged the
  new #180 head `63e7aa6` first. All 4 must-fix + all 7 should-fix done (none deferred) — see "Part A — UX fix round".
  Back to REVIEW (claude-ux re-check + claude-qa).
- 2026-12-12 claude-web: fix round 2 on PR #187 after claude-qa CHANGES REQUESTED @ `73da2c1` (review
  `reports/reviews/2026-12-12_2300_PR-187_T-0096-partA_qa.md`). F1 + F2 fixed, F3 recorded (E2E → Part B), cheap minors
  F4–F6 fixed too. See "Part A — QA fix round". Back to REVIEW (claude-qa re-check).

### Part A — QA fix round (PR #187)
- **F1 (must) stale "load more":** `AuditPage` and `LegalEntitiesPanel` keep a `generation` ref, bumped on every
  first-page load (filter apply / clear / retry) and on unmount. A load-more response from an older generation is
  dropped (no state change); the merge is a functional `setList` so an entity saved while the page was loading is kept.
  Chose a generation ref over AbortController: `callApi` wraps the generated client without a signal today, and the
  ref also covers the "late success" case. Regression tests: `AuditPage.test.tsx` "drops a load more answer that
  arrives after the filters changed" (deferred response released after Apply → only the filtered row);
  `CompanyPage.test.tsx` entity added while load-more is pending.
- **F2 (should) flaky routing test:** `routing.test.tsx` imports all lazy page modules in `beforeAll` (60 s hook timeout),
  so `React.lazy` resolves from the module cache and `findBy` no longer races a cold transform. 3/3 full runs green.
- **F3 (minor) E2E:** DEFERRED to Part B — Part B TODO already lists "E2E (Playwright, `tests/e2e/**`, claude-qa
  sign-off) for all admin screens"; Part A screens will be covered there with `page.route` mocks.
- **F4:** new `lib/appendUnique.ts` — load-more skips ids already shown (a locally created entity no longer shows twice).
- **F5:** new `lib/digits.ts` `toLatinDigits` (U+0660–0669, U+06F0–06F9 → 0–9). Legal-entity code/number fields
  (`LTR_FIELDS`) are converted before validation and in the request body; names untouched. Settings integer inputs are
  now `type="text" inputMode="numeric"` (a number input empties itself on Arabic-Indic digits) and convert via
  `integerInput`; non-integer text is sent as-is and the server rejects it (field error shown). Browser `min`/`max` hints
  dropped with `type="number"` (they were hints only; server is the authority).
- **F6:** audit detail values use `wrap-break-word` (no mid-token split; the change table scrolls sideways if needed);
  IDs/IP keep wrapping via `wrap-anywhere` instead of `break-all`.

### Part A — UX fix round (PR #187)
Must fix:
1. Focus ring on focusable containers: new `focusRingClasses` (`components/ui/field.tsx`, same ring as controls) on the
   company + settings `Tabs.Content` and both table scroll regions (entities, audit).
2. Entities "load more" row: `rowFocusClasses` = 2px `outline-ring` inset outline + `bg-accent` (box-shadow rings don't
   paint on `<tr>`).
3. `Field` passes `aria-required` to the control (`FieldControlProps`); the visual `*` stays `aria-hidden`.
4. Audit detail: changed fields show their screen label (`fieldLabelKey`: legal entity → `entities.field.*`, company
   names `display_name_*` / `company.display_name_*` → `company.field.*`, settings key → `settings.key.*.label`) with
   the code small + LTR underneath; unknown fields show the code only. Time: ONE company-time (Saudi) timestamp with
   seconds (`formatInstant(..., { withSeconds })` in date-utils, `instantPrecise` formatter); raw UTC ISO removed
   (kept only in `<time dateTime>`).
Should fix: digits labelled `0123` / `٠١٢٣` (no words; i18n test allow-lists the `0123` sample); time zones show the
city name (`الرياض (Asia/Riyadh)`, 10 common zones listed first, others as IANA code); empty-state titles no longer
repeat the page title (`entities.empty_title`, `audit.empty_title`); `audit.open` no longer starts with «—»;
`common.required` → «هذا الحقل مطلوب.» and `common.tooLong` states the limit (`{{max}}`); profile form: focus moves into
the form on Edit and back to "Edit" on save/cancel, "Saved" inside a persistent `role=status` live region;
`scroll-pb-24` removed — scroll padding now on `html:has([data-sticky-actions])` (the document scrolls).
Also: after merging #180 the server's idle-timeout range is 5–60 (was 5–240 in the web copy/range) — web range + ar/en
copy synced.

### ADR-0017 (accepted 2026-12-10) — note for Part B
Tenant admins get NO "reset MFA" and NO "set password" actions (Keycloak owns credentials). Part A has none (checked:
no such action/string in `web/src` or the `admin` namespace). Part B users screen must not add them either.

### Part A — decisions (my defaults, reviewable; Owner asked for speed, no stop-and-ask)
1. **Router:** no router existed. Added a ~50-line History-API router (`web/src/app/router.tsx`: `usePathname`,
   `navigate`, `Link`) instead of a router library — a new framework-level dep needs an ADR (CONSTRAINTS §4). Proposal
   for orch: ADR for a router library (TanStack Router / React Router) when nested routes + params arrive.
2. **File locks widened inside my own zone** (all claude-web): `web/src/app/{App,router}.tsx`, `app/layout/NavLinks.tsx`,
   `web/src/lib/{apiResult,permissions}.ts(x)`, `web/src/components/ui/{dialog,field}.tsx`,
   `web/src/components/states/ApiFailureState.tsx`, `web/src/components/common/PageHeader.tsx`, `web/src/test/*`,
   new i18n namespace `admin` (`packages/i18n/locales/{ar,en}/admin.json`, `src/index.ts`, test), AREA.md maps.
3. **Permissions seam:** `PermissionsProvider` / `usePermissions().can(code)`. Until T-0093 exposes the caller's
   permissions, everything is "unknown → offered" and the SERVER decides (403 → denied state on load, inline
   "not allowed" on save). Read-only variants (no edit/add buttons, disabled settings + note) are built and tested by
   injecting a known permission list.
4. **401** (all endpoints answer 401 until auth lands) shows the error state with the "session ended" text + reference;
   the sign-in dialog of ux/01 §9 comes with Part B.
5. **Contract wins over the UX wireframe** (ux/README rule): CR number = 1–20 digits (not "10 digits"); no delete for
   legal entities (contract: never deleted → `status` INACTIVE, with a hint in the drawer); no logo upload (no API);
   no "last changed by" line (no API — could come from the audit log later); no employee-count column (Phase 4).
   Every LegalEntityInput field is in the drawer (names/status, government, payroll bank, national address);
   `payroll_iban_last4` read-only; `mhrsd_establishment_no` not shown (derived).
6. **Settings:** one draft set for the page, saved per group (PATCH only the keys that really change; "restore default"
   = `value: null`). Security group asks for confirmation (Cancel focused first). Browser "leave site?" prompt when
   there are unsaved changes; switching group keeps drafts (no in-app leave dialog — there is no in-app navigation
   guard in the mini router yet). Unknown future keys render generically by `value_type`. Server field errors
   `changes[i].*` are mapped back to their setting.
7. **Audit viewer:** filters actor (user ID — a name picker needs the Users API, Part B), record type, action (known
   values from the backend today), from/to dates (native date inputs; the shared Hijri+Gregorian picker does not exist
   yet). Default range: last 7 days; screen dates are inclusive, converted to UTC instants at Saudi midnight (UTC+3)
   with `to` = next day (API `to` is exclusive) — reading `general.timezone` app-wide is a Part B follow-up.
   Cursor "load more" focuses the first new row. Detail dialog: before/after table, `[REDACTED]`/`[CHANGED]` shown as
   words, `has_encrypted_values` note, IP, copyable reference. Unknown actions/record types show their code.
8. Stale state: N/A — all data on these screens is native (not mirrored).
9. T-0040 §3 D2.7 (AC-C1…C4) are server/serving-side (CSRF token, Origin check, headers). Web side today: no inline
   script, same-origin client. Sending the CSRF token on PUT/POST/PATCH needs the session API (T-0093) → Part B.

### Findings for other owners (not my zone — for claude-orch / claude-backend)
- Contract: `AuditEventView.before/after` are `type: [object, "null"]` without `additionalProperties`, so the generated
  client types them `Record<string, never>`. Suggest `additionalProperties: true` in `contracts/openapi.yaml`. The web
  reads them as unknown values meanwhile (no runtime impact). Still open after the fix round: the contract file is
  claude-backend's, so not changed here — left for claude-backend (via orch).

### Part B — TODO (keep card ACTIVE)
- [ ] Users screen `/admin/users` (invite, deactivate, roles per user) — needs T-0093 identity API.
- [ ] Roles & permissions matrix `/admin/roles` (read-only) — needs T-0094 access API.
- [ ] Real permissions from the session into `PermissionsProvider`; hide nav items the user can't open.
- [ ] 401 → session-ended dialog (ux/01 §9) and CSRF token on non-safe requests (T-0040 AC-C1/C3 client part).
- [ ] Audit actor: show user names + picker (Users API); date filters with the shared Hijri+Gregorian picker.
- [ ] Read `general.timezone` / `display.*` settings app-wide (dates, audit day boundaries).
- [ ] E2E (Playwright, `tests/e2e/**`, claude-qa sign-off) for all admin screens.
- [ ] ADR-0017: no "reset MFA" / "set password" actions for tenant admins on the users screen.

## Evidence (Part A)
- Unit/integration tests (Vitest, real generated client over a fake network): `npm --prefix web run test` →
  **13 files, 256 tests passed** (new: `CompanyPage.test.tsx` 18, `legalEntityForm.test.ts` 12, `SettingsPage.test.tsx` 12,
  `AuditPage.test.tsx` 14, `app/routing.test.tsx` 5). States covered per screen: loading, empty, error (+ retry,
  network failure), denied (403), 401, read-only, validation (client + server 400/409), pagination.
- `npm --prefix packages/i18n run test` → 11 passed (ar/en parity incl. `admin`, Arabic script in every ar string,
  no dots in keys). `npm --prefix packages/date-utils run test` → 39 passed.
- `npm run lint -w @datropix/web` → clean (logical CSS + tokens only). `npm run typecheck` clean.
- `npm run build -w @datropix/web` → OK; built CSS has no physical properties; largest chunk 463.9 kB ≤ 500 kB
  (page chunks: Company 17 kB, Audit 12 kB, Settings 11 kB).
- Real browser (headless Edge, `vite preview`, mocked API): RTL at 1280 and 375 px — side nav at inline-start, drawer on
  the inline-END edge (x = 0 in RTL), audit 403 → denied page. Found + fixed: `sr-only` text inside table scroll boxes
  escaped the clip and widened the page at 375 px (scroll boxes are now `relative`).
- Synthetic data only; nothing applied to AWS.

## Evidence (Part A — UX fix round)
- `npm test` (web) → **13 files, 258 tests passed** (new/changed: audit detail label + code + single Saudi time with
  seconds and no raw UTC; `fieldLabelKey` mapping; profile focus in/out + `aria-required` + status live region;
  time-zone city label).
- `packages/date-utils` → 40 passed (new: `withSeconds`). `packages/i18n` → 11 passed (ar/en parity).
- `npm run lint` (eslint + stylelint) clean; `tsc` clean; `npm run build` OK — built CSS has no physical properties,
  largest chunk 464.9 kB ≤ 500 kB.

## Evidence (Part A — QA fix round)
- `npm --prefix web run test -- --run` → **13 files, 263 tests passed, 3 of 3 full runs** (new: audit stale load-more,
  entity added during load-more + dedupe, Arabic-Indic digits in drawer + form model + `integerInput`).
- `npm --prefix web run lint` clean; `typecheck` clean; `build` OK — no physical CSS properties, largest chunk
  464.9 kB ≤ 500 kB; built CSS contains `overflow-wrap:break-word` / `anywhere` utilities.
