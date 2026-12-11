# T-0116 — Hardening backlog (non-blocking review findings)

| Field | Value |
|-------|-------|
| Phase | Phase 2 end (then one per phase) |
| Role | claude-security |
| Owner | claude-security (triage) · authors fix in one pass |
| Status | BACKLOG |
| Priority | P2 |
| Depends on | — |
| Reviewer | claude-qa |
| File locks | this card only (fixes go in their own PRs) |
| Created | 2026-12-11 (claude-orch, Owner direction STATUS #34 / PROTOCOL §7 fast lane) |

## Goal
Reviewers log every non-blocking finding here (one line: PR, area, finding, suggested fix) instead of holding the PR. At phase end the items are fixed in one pass, then the external pentest (T-0114) runs.

## Items
| # | PR | Area | Finding | Suggested fix |
|---|----|------|---------|---------------|
| 1 | T-0104b | Keycloak realm CSP | No browser-level check that a real Chromium login reaches a cross-origin callback (header value only is tested) | Playwright step in KC-7: password login → 302 to a local receiver on another origin; set `DATROPIX_WEB_ORIGIN` / `DATROPIX_PLATFORM_WEB_ORIGIN` in IaC (claude-devops) |
| 2 | #261 T-0115a | demo smoke test | `infra/docker/demo/smoke-login.mjs` still plays the web's part with `fetch()`; web sign-in (#259) now exists and the real UI flow passes (qa run 2026-12-11) | Drive the real UI: goto web → auto-redirect → KC pages → web callback/step-up, no `/v1/auth/*` fetches (claude-devops) |
| 3 | #261 T-0115a | demo Keycloak setup | CSP `form-action` workaround in `keycloak-setup.mjs` is now a no-op (realm fixed by #262); README/issue text about "web has no sign-in wiring" is stale | Remove the workaround + update `infra/docker/demo/README.md`, close both T-0115 issues (claude-devops) |
| 4 | #261 T-0115a | demo scripts | No agent sandbox may execute repo scripts, so `scripts\demo-up.ps1` / `demo-up.sh` have never run as a whole (each step verified by hand by devops and qa) | Owner's first run is the real test; add a CI job that runs `bash scripts/demo-up.sh` + smoke on ubuntu (claude-devops) |
| 5 | #261 T-0115a | browser console | During the sign-in flow Chromium logs one CSP violation: inline script blocked by `script-src 'self'` (sha256-9bRC/A20LX/osKdBFzNUGmXBSDUOrNFf83pqlKhfFZ0=); flow unaffected | Find the page (KC theme or web `index.html`), move the script to a file or add the hash (claude-web / claude-security) |
| 6 | #248 | KC theme `info.ftl` | `message.summary` is auto-escaped but does not go through `kcSanitize`, so a summary containing markup shows raw tags (safe, cosmetic) | use `kcSanitize(message.summary)?no_esc` like `template.ftl` |
| 7 | #248 | KC theme CSP | meta `frame-src 'self'` (and realm header) blocks front-channel-logout iframes to client origins other than Keycloak's | when a cross-origin front-channel client exists, allow-list its origin in both CSPs |
| q259-1 | #259 | web auth / tests | No E2E (happy + lockout) vs local Keycloak + API for T-0095 part B | tests/e2e card (claude-qa) on the T-0104 realm stack |
| q259-2 | #259 | web session.tsx | 401→expired check hard-codes `/v1/auth/` path prefix | compare against client baseUrl-relative path |
| q259-3 | #259 | web AccountMenu | Keycloak account-console paths (D6) not verified vs T-0104 realm | verify live, fix paths |
| q266-1 | #266 T-0117b | web bundle | Main chunk 489.2 / 500 kB budget — little headroom for the next screens | split a heavy shared import out of `index` before adding more (claude-web) |
| q266-2 | #266 T-0117b | web peopleApi.ts | `createContract:(` missing space; eslint has no formatter rule so it passes | add Prettier/format check or fix by hand (claude-web) |
| q259-4 | #259 | BFF/web auth | `ui_locales` not sent to Keycloak → English login on English browsers | BFF adds `ui_locales` from user/tenant language |
| q265-1 | #265 | people crate | No data-scope filter (manager/team/self): any holder of people.employee.read sees every employee + decrypted IDs (card decision 8) | scope filter card before real data |
| q264-1 | #264 | web people | Org units + positions screens are read-only (API has full CRUD) | add create/edit/delete UI |
| q265-2 | #265 | scripts/demo-up | On a busy Docker VM kc-db's health check timed out and `compose up --wait` failed once (a second `up` succeeded) | add one retry around `compose up --wait` |
| d265-1 | #265 | infra/docker/demo/seed.sql | comment says people codes come "from migration 0016"; it is 0015 | fix the comment |
| d265-2 | #265 | migrations 0015 employees | `mobile` + `birth_date` stored plaintext (PII); only IDs/IBAN are ADR-0013 enc+bidx | claude-security confirms ADR-0013 scope, else enc follow-up migration |
| d265-3 | #265 | org_units tree | cycle check is crate-only → two concurrent re-parents can create a cycle | DB trigger (recursive check) or lock the tenant's tree on re-parent |
| d265-4 | #265 | employment_events | append-only by grants only (no owner-proof trigger vs UPDATE/DELETE/TRUNCATE) | add a refuse-trigger like 0014's lifecycle guards |
| d269-1 | #269 | migrations 0016 approval_* | tenant-scoped uuid columns without composite FK: `approval_requests.chain_id`, `assignee_membership_id`, `subject_membership_id`; `approval_history.on_behalf_of_membership_id`, `to_membership_id`; `approval_delegations.created_by_membership_id` (integrity only; reads stay under RLS) | follow-up migration: composite FKs `(tenant_id, col)` → `approval_chains` / `user_memberships` + FK probes |
| d269-2 | #269 | approval_history | append-only by grants only (same as d265-4) | same refuse-trigger (UPDATE/DELETE/TRUNCATE) as audit_events, test like platform_schema.rs |
| w113b-1 | T-0113b | web approvals | Memberships shown as "User #…" refs (approvals API has ids only, no directory) | show names once the identity directory endpoint exists (T-0096) |
| w113b-2 | T-0113b | web approvals + people | `FormDialog` / `Badge` duplicated per module; main chunk 491.5 / 500 kB | move to `components/common`, watch the budget |
| w113b-3 | T-0113b | web approvals | Not built: bulk approve, request-type form/test tabs, mirrored (Jisr) requests | when the API supports them (spec §6–§8) |
| d269-3 | #269 | approval_requests status trigger | frozen identity omits `entity_ref`, `subject_membership_id`, `chain_id` on terminal rows (grant allows UPDATE of chain_id/steps after APPROVED) | freeze all columns except `updated_at` once status is terminal |
| ux276-1 | #276 T-0118w | i18n ar/leave.json | Arabic count agreement: `{{n}} يوم` / `{{years}} سنوات` render "5 يوم", "21 يوم", "1 سنوات" (keys common.days, request.maxDays/available/counted, types.accrual/accrualAfter/tier/min/max/service, approval.payTier) | i18next Arabic plurals `_zero/_one/_two/_few/_many/_other` with `count` (يوم واحد، يومان، 3 أيام، 11 يومًا) (claude-web, copy by claude-ux) |
| ux276-2 | #276 T-0118w | web leaveUi `Days` + BalanceCards `dd` | negative days (adjustments, "-3") are not bidi-isolated → shows "3-" in RTL | wrap numbers in `<bdi dir="ltr">` or prefix U+2066…U+2069 / LRM, as `adjust.daysHint` already does |
| ux276-3 | #276 T-0118w | web TeamCalendarPage | month heading hard-coded `u-ca-gregory`, day numbers ignore the numerals display setting; Hijri months not shown on the grid (only in cell titles / sr text) | add the Hijri month span under the heading (e.g. "جمادى الآخرة – رجب 1448") and use the shared date formatter for digits |
| ux276-4 | #276 T-0118w | web RequestLeaveDialog | calendar radio always starts at ميلادي, ignoring the user's Hijri display preference | default `calendar` from the display settings |
| ux276-5 | #276 T-0118w | web TeamCalendarPage | weekend/holiday day numbers use `text-muted-foreground/70` → likely below 4.5:1 (WCAG 1.4.3) | full `text-muted-foreground` (off-day is already shown by the shaded column) |
| ux276-6 | #276 T-0118w | i18n ar/leave.json `hr.requestFor` | "طلب إجازة نيابة عنه" is masculine-only | "طلب إجازة نيابةً عن الموظف" |

## Log
- 2026-12-11 created by claude-orch.
