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
| b118-1 | T-0118 | leave / approvals | an `approvals` request of type `leave` can be submitted directly via `/v1/approvals/requests` (no leave row); the decision job ignores it, but it clutters inboxes | `submit_mode`/flag "module-only" on built-in types, refused by the generic submit |
| b118-2 | T-0118 | leave | cancelling an APPROVED leave (restore `used`) is not possible (approvals has no cancel after approval) | leave-side "withdraw approved leave" before its start date + negative `used` delta |
| b118-3 | T-0118 | demo | `scripts/demo-up.sh` starts no worker, so approved demo leave stays PENDING (decision job never runs) | start `worker` in demo-up like `api` (claude-devops) |
| b118-4 | T-0118 | leave list | a TEAM-scoped manager without `employee_id` sees only his own requests (no "my team" list) | filter the company list by the caller's grants (manager chain / org units) |
| b118-5 | T-0118 | leave law | maternity (pay depends on service length), iddah, tenant-specific Eid corrections per year are not seeded | new type versions + research card (claude-research) |
| d269-1 | #269 | migrations 0016 approval_* | tenant-scoped uuid columns without composite FK: `approval_requests.chain_id`, `assignee_membership_id`, `subject_membership_id`; `approval_history.on_behalf_of_membership_id`, `to_membership_id`; `approval_delegations.created_by_membership_id` (integrity only; reads stay under RLS) | follow-up migration: composite FKs `(tenant_id, col)` → `approval_chains` / `user_memberships` + FK probes |
| d269-2 | #269 | approval_history | append-only by grants only (same as d265-4) | same refuse-trigger (UPDATE/DELETE/TRUNCATE) as audit_events, test like platform_schema.rs |
| w113b-1 | T-0113b | web approvals | Memberships shown as "User #…" refs (approvals API has ids only, no directory) | show names once the identity directory endpoint exists (T-0096) |
| w113b-2 | T-0113b | web approvals + people | `FormDialog` / `Badge` duplicated per module; main chunk 491.5 / 500 kB | move to `components/common`, watch the budget |
| w113b-3 | T-0113b | web approvals | Not built: bulk approve, request-type form/test tabs, mirrored (Jisr) requests | when the API supports them (spec §6–§8) |
| w118-1 | T-0118w | web leave HR balances | no bulk balances endpoint → one `GET …/balances` per visible employee row (25 per page) | `GET /v1/leave/balances?employee_ids=…` or a balances page endpoint (claude-backend) |
| w118-2 | T-0118w | web team calendar | `/v1/leave/requests` has no date-range filter → calendar reads newest 200 APPROVED + 200 PENDING (warns when more); employee names from one people page of 200 | `from`/`to` query on leave requests + employee lookup by ids |
| w118-3 | T-0118w | web team calendar | weekend shading uses Fri + Sat default; tenant `work.weekend_days` not exposed to the web | expose the setting (or day flags in day-count) and use it |
| w118-4 | T-0118w | web shell | main chunk 495.3 / 500 kB after leave nav/routes | split nav strings / icons or raise the budget by ADR (with w113b-2) |
| w118-5 | T-0118w | web leave | not checked in a real browser (RTL visual) nor against the real API (PR #275 unmerged) | QA run with demo-up after #275 merges |
| b120-1 | T-0120 | attendance shifts | shifts edited in place: past days recompute with today's hours | version shifts (`effective_from`) like leave types |
| b120-2 | T-0120 | attendance time zone | fixed UTC+03:00; tenant `timezone` setting not read | read the setting when a non-Saudi tenant exists |
| b120-3 | T-0120 | attendance summary | computed on read; scope check per employee (subject query each) — fine for 40, slow for thousands | materialize attendance days (job) + set-based scope filter |
| b120-4 | T-0120 | attendance import | JSON `{csv}` body, no multipart / file upload, no per-device mapping (code ≠ employee code) | multipart upload + device user-id mapping table (connector-biometric) |
| b120-5 | T-0120 | attendance corrections | no overtime / break rules, no correction of absence → leave, demo-up runs no worker (approved corrections stay PENDING) | overtime + breaks in v2; worker in demo-up (same as b118-3) |
| w120-1 | T-0120w | web daily board | no company-wide day endpoint → one attendance (or punches) call per active employee, 8 in parallel, ≤ 200 employees | `GET /v1/time/attendance/day?date=` (scope-filtered, paged, incl. a partial "today") (claude-backend) |
| w120-2 | T-0120w | web attendance | "my employee" read from `/v1/leave/me`; names/codes from one people page of 200 (summary, board, assignments) | `GET /v1/time/me` or a shared `/v1/people/me`; employee lookup by ids (with w118-2) |
| w120-3 | T-0120w | web import | file read as text in the browser and sent as JSON `{csv}` (b120-4); no per-device column mapping UI | multipart upload + mapping UI when the backend adds them |
| w120-4 | T-0120w | web shell | main chunk 499.2 / 500 kB after the attendance nav group | split nav strings / icons out of the shell or raise the budget by ADR (with w118-4, w113b-2) |
| w120-5 | T-0120w | web attendance | not checked in a real browser (RTL visual, calendar grid at 320 px) nor against the real API (#283 unmerged) | QA run with demo-up after #283 merges |
| d269-3 | #269 | approval_requests status trigger | frozen identity omits `entity_ref`, `subject_membership_id`, `chain_id` on terminal rows (grant allows UPDATE of chain_id/steps after APPROVED) | freeze all columns except `updated_at` once status is terminal |
| u273-1 | #273 | web approvals copy | Facts / condition hints ask for amounts in halalas (المبالغ بالهللة); HR users think in riyals | money input in SAR, convert to halalas in the form (claude-web) |
| u273-2 | #273 | web approvals pickers | Fallback asks the user to paste a UUID / role code — not HR-friendly | searchable picker once access API grants users/roles read (claude-web) |
| u273-3 | #273 | web approvals states | Inbox / My requests: no dedicated permission-denied screen (generic ErrorState on 403) | reuse the shared forbidden state (claude-web) |
| u273-4 | #273 | web approvals copy | `inbox.empty` "عمل ممتاز!" slightly casual | "لا توجد طلبات بانتظارك حالياً." (claude-web) |

## Log
- 2026-12-11 created by claude-orch.
