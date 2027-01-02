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
| q269-1 | #269 | approvals `requests::inbox` | role-assigned requests listed for any held role ignoring its scope (TEAM/LEGAL_ENTITY) + membership status; `decide` enforces scope → over-exposure within the tenant | reuse `holds_role_for` scope logic in the inbox query |
| q269-2 | #269 | api + worker approvals wiring | still `MembershipDirectory` although people (#265) is merged → DIRECT_MANAGER steps always fall back to HR_ADMIN | implement `OrgDirectory` over people and wire it in both bins |
| q269-3 | #269 | approvals `decide` | deciding an already-decided request → 403 (authority before status), expected 409 | check status before authority (no hint leak: same tenant, caller can read it) |
| q269-4 | #269 | migration 0016 | `approval_requests.chain_id`, history `to_/on_behalf_of_membership_id`, delegations `created_by_membership_id` have no composite FK | add composite FKs in a follow-up migration |
| q269-5 | #269 | approvals spec §12 | "mirrored Jisr requests are read-only" deferred by design delta D1 | own card with the Jisr mirror |
| ~~b118-1~~ CLOSED by T-0188 (#423) | T-0118 | leave / approvals | an `approvals` request of type `leave` can be submitted directly via `/v1/approvals/requests` (no leave row); the decision job ignores it, but it clutters inboxes | `submit_mode`/flag "module-only" on built-in types, refused by the generic submit |
| b118-2 | T-0118 | leave | cancelling an APPROVED leave (restore `used`) is not possible (approvals has no cancel after approval) | leave-side "withdraw approved leave" before its start date + negative `used` delta |
| b118-3 | T-0118 | demo | `scripts/demo-up.sh` starts no worker, so approved demo leave stays PENDING (decision job never runs) | start `worker` in demo-up like `api` (claude-devops) |
| b118-4 | T-0118 | leave list | a TEAM-scoped manager without `employee_id` sees only his own requests (no "my team" list) | filter the company list by the caller's grants (manager chain / org units) |
| b118-5 | T-0118 | leave law | maternity (pay depends on service length), iddah, tenant-specific Eid corrections per year are not seeded | new type versions + research card (claude-research) |
| d269-1 | #269 | migrations 0016 approval_* | tenant-scoped uuid columns without composite FK: `approval_requests.chain_id`, `assignee_membership_id`, `subject_membership_id`; `approval_history.on_behalf_of_membership_id`, `to_membership_id`; `approval_delegations.created_by_membership_id` (integrity only; reads stay under RLS) | follow-up migration: composite FKs `(tenant_id, col)` → `approval_chains` / `user_memberships` + FK probes |
| d269-2 | #269 | approval_history | append-only by grants only (same as d265-4) | same refuse-trigger (UPDATE/DELETE/TRUNCATE) as audit_events, test like platform_schema.rs |
| w113b-1 | T-0113b | web approvals | Memberships shown as "User #…" refs (approvals API has ids only, no directory) | show names once the identity directory endpoint exists (T-0096) |
| w113b-2 | T-0113b | web approvals + people | `FormDialog` / `Badge` duplicated per module; main chunk 491.5 / 500 kB | move to `components/common`, watch the budget |
| w113b-3 | T-0113b | web approvals | Not built: bulk approve, request-type form/test tabs, mirrored (Jisr) requests | when the API supports them (spec §6–§8) |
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
| q285-1 | #285 | web shell | after merging main (today board + attendance) main chunk 499.6 / 500 kB — the next nav item breaks the build | do w120-4 before the next module adds shell code |
| q285-2 | #285 | i18n time | `"{{n}} دقيقة"` etc. have no Arabic plural forms (1/2/3–10 minutes read oddly) | i18next `_one/_two/_few/_many` keys for ar counts |
| w118-1 | T-0118w | web leave HR balances | no bulk balances endpoint → one `GET …/balances` per visible employee row (25 per page) | `GET /v1/leave/balances?employee_ids=…` or a balances page endpoint (claude-backend) |
| w118-2 | T-0118w | web team calendar | `/v1/leave/requests` has no date-range filter → calendar reads newest 200 APPROVED + 200 PENDING (warns when more); employee names from one people page of 200 | `from`/`to` query on leave requests + employee lookup by ids |
| w118-3 | T-0118w | web team calendar | weekend shading uses Fri + Sat default; tenant `work.weekend_days` not exposed to the web | expose the setting (or day flags in day-count) and use it |
| w118-4 | T-0118w | web shell | main chunk 495.3 / 500 kB after leave nav/routes | split nav strings / icons or raise the budget by ADR (with w113b-2) |
| w118-5 | T-0118w | web leave | not checked in a real browser (RTL visual) nor against the real API (PR #275 unmerged) | QA run with demo-up after #275 merges |
| d269-3 | #269 | approval_requests status trigger | frozen identity omits `entity_ref`, `subject_membership_id`, `chain_id` on terminal rows (grant allows UPDATE of chain_id/steps after APPROVED) | freeze all columns except `updated_at` once status is terminal |
| ux276-1 | #276 T-0118w | i18n ar/leave.json | Arabic count agreement: `{{n}} يوم` / `{{years}} سنوات` render "5 يوم", "21 يوم", "1 سنوات" (keys common.days, request.maxDays/available/counted, types.accrual/accrualAfter/tier/min/max/service, approval.payTier) | i18next Arabic plurals `_zero/_one/_two/_few/_many/_other` with `count` (يوم واحد، يومان، 3 أيام، 11 يومًا) (claude-web, copy by claude-ux) |
| ux276-2 | #276 T-0118w | web leaveUi `Days` + BalanceCards `dd` | negative days (adjustments, "-3") are not bidi-isolated → shows "3-" in RTL | wrap numbers in `<bdi dir="ltr">` or prefix U+2066…U+2069 / LRM, as `adjust.daysHint` already does |
| ux276-3 | #276 T-0118w | web TeamCalendarPage | month heading hard-coded `u-ca-gregory`, day numbers ignore the numerals display setting; Hijri months not shown on the grid (only in cell titles / sr text) | add the Hijri month span under the heading (e.g. "جمادى الآخرة – رجب 1448") and use the shared date formatter for digits |
| ux276-4 | #276 T-0118w | web RequestLeaveDialog | calendar radio always starts at ميلادي, ignoring the user's Hijri display preference | default `calendar` from the display settings |
| ux276-5 | #276 T-0118w | web TeamCalendarPage | weekend/holiday day numbers use `text-muted-foreground/70` → likely below 4.5:1 (WCAG 1.4.3) | full `text-muted-foreground` (off-day is already shown by the shaded column) |
| ux276-6 | #276 T-0118w | i18n ar/leave.json `hr.requestFor` | "طلب إجازة نيابة عنه" is masculine-only | "طلب إجازة نيابةً عن الموظف" |
| q275-1 | #275 | leave API tests | no committed HTTP-level test of submit → manager → HR → decision job → balance (+ self-approve / step-skip / cross-tenant probes); only crate-level DB tests | add an `api` integration test (template in review 2026-12-11_2145_claude-qa_T-0118) |
| q276-1 | #276 | scripts/demo-up | demo starts api + web but NOT the worker → in the Owner's demo an approved leave stays PENDING and the balance never moves | start `worker` (role app_worker) in step 7 + pid/log like the api |
| q276-2 | #276 | scripts/demo-up | fresh clone: `packages/design-tokens/dist/tokens.css` is not built → Vite overlay "no valid target file" on every page | run `npm run build -w @datropix/design-tokens` after `npm ci` |
| q276-3 | #276 | web approvals detail | right after the last approval the "Leave details" status still says PENDING (worker applies ~1 s later, page never refreshes) | refetch the leave row once after a decision (or poll briefly) |
| q276-4 | #276 | web approvals detail | generic "Request details" card repeats the facts with raw keys/values (`leave_type_code` / `annual`, `days`) under the new Leave details | hide generic facts for `leave` requests (or label them) |
| q276-5 | #276 | web leave calendar | an employee sees his own leave labelled "موظف" (no people:read → W4 fallback) | use the caller's own name (MyLeave / session) for his row |
| q276-6 | #276 | approvals history (demo) | step 2 (hr_admin, no SLA) logs «صُعّد بعد تجاوز المدة المحددة — بواسطة النظام · إلى owner» the same minute (no hr_admin holder → escalation, but worded as a timeout) | claude-backend: distinct wording/event for "no approver → escalate" |
| u273-1 | #273 | web approvals copy | Facts / condition hints ask for amounts in halalas (المبالغ بالهللة); HR users think in riyals | money input in SAR, convert to halalas in the form (claude-web) |
| u273-2 | #273 | web approvals pickers | Fallback asks the user to paste a UUID / role code — not HR-friendly | searchable picker once access API grants users/roles read (claude-web) |
| u273-3 | #273 | web approvals states | Inbox / My requests: no dedicated permission-denied screen (generic ErrorState on 403) | reuse the shared forbidden state (claude-web) |
| u273-4 | #273 | web approvals copy | `inbox.empty` "عمل ممتاز!" slightly casual | "لا توجد طلبات بانتظارك حالياً." (claude-web) |
| b120-db1 | #283 | time_corrections grants | INSERT grant includes `status` + `decided_at` → a runtime caller can insert an already-decided correction (only the crate prevents it) | drop both from the INSERT grant or BEFORE INSERT check `status = 'PENDING'` (claude-db) |
| b120-db2 | #283 | time_corrections trigger | `approval_request_id` stays updatable after a decision | freeze it in `time_corrections_check_status` like 0016 (claude-db) |
| b120-db3 | #283 | time_shift_assignments | no exclusion against overlapping ranges for the same employee / org unit → resolution depends on query order | `EXCLUDE USING gist` (btree_gist) or documented "latest effective_from wins" + test (claude-db) |
| q283-1 | #283 | attendance import | line errors differ `UNKNOWN_EMPLOYEE` vs `OUT_OF_SCOPE` → scoped HR can probe which employee codes exist (same tenant) | one code for both when the caller lacks a company scope |
| q283-2 | #283 | attendance shift-assignments | `GET /v1/time/shift-assignments` needs `time.attendance.read` at ANY scope → an employee lists all company assignments (employee ids) | filter by scope or require company scope |
| q283-3 | #283 | attendance reads | GET days / summary / corrections run `ensure_setup` (insert default shift + approval type) → a read can write company setup | seed on first write or tenant provisioning |
| q283-4 | #283 | attendance corrections | concurrent same-day submits hit the partial unique index (23505) — confirm it maps to 409, not 500 (code reading only) | map unique violation → 409 PENDING_EXISTS + test |
| q283-5 | #283 | demo-seed-time | seeded month (previous month) shows no HOLIDAY / ON_LEAVE day for anyone → Owner demo cannot show those statuses | seed one approved leave inside the seeded month |
| q281-1 | #281 | leave carry-over | Default cap 30 applies retroactively to every existing company on deploy; balances above 30 drop silently | release note / per-tenant opt-in or effective-from date (claude-backend + orch) |
| q281-2 | #281 | leave carry-over law | Forfeiting accrued statutory annual leave vs Art. 109/111 (pay for accrued leave at end of service) unverified | legal check before a real tenant relies on it (claude-research) |
| q281-3 | #281 | web settings | `GROUP_ORDER` has no `LEAVE` / `TODAY` groups → new settings not editable in the UI | add groups + copy (claude-web) |
| q282-1 | #282 | today job | Due date changes inside the same bucket (e.g. document renewed to another date still ≤ 90 d): INSERT hits the unique key (DO NOTHING) and the DELETE removes the old row → alert missing until the next run | DO UPDATE SET due_date (or delete before insert) (claude-backend) |
| q282-2 | #282 | today board | Manager (TEAM scope) sees APPROVAL_OVERDUE alerts for team members' requests he is not an approver of (request id + due date only) | confirm intended or filter by inbox rule (claude-backend) |
| q282-3 | #282 | today tests | Worker binary path (schedule → claim → GenerateHandler) not run end to end; handler only called directly | one worker-level test (claude-backend) |
| d282-1 | #282 | 0018 today_alerts grants | app_user has INSERT + DELETE on `today_alerts` although only the job (app_worker) writes/removes alerts | grant INSERT/DELETE to app_worker only (new migration) |
| d282-2 | #282 | 0018 today_alerts checks | no CHECK tying `employee_id` / `detail_code` to `kind` | CHECK: employee_id NOT NULL unless APPROVAL_OVERDUE; detail_code only for DOCUMENT_EXPIRING |
| d282-3 | #282 | 0018 receipts → memberships FK | no ON DELETE: a hard-deleted membership with receipts is blocked (OK while memberships are only deactivated) | ON DELETE CASCADE when membership deletion is introduced |
| b118b-1 | T-0118b | leave carry-over cap | the cap is applied to every past service year with TODAY's setting value (lowering it is retroactive) | store the cap per year-end (snapshot) if the Owner wants it per year (claude-backend) |
| w119-1 | T-0119w | web today copy | Arabic plural agreement: `بعد {{n}} يوم`, `منذ {{n}} يوم`, `{{n}} طلبات`, `{{n}} موظف` are one form for every n | i18next plural keys `_one/_two/_few/_many/_other` (claude-ux copy pass) |
| w119-2 | T-0119w | web today | QA click-through in a real browser not run (browser blocked in the QA session); author's headless Edge RTL 390/1366 px is the evidence | QA browser run at demo-up |
| w119-3 | T-0119w | web shell | main chunk 495.9 / 500 kB after the Today board | with w118-4 / w113b-2 |
| d291-1 | #291 | payroll 0020 trigger race | `payroll_run_children_check_open` reads the run status without a row lock; an entry/payslip committed concurrently with CALCULATED→REVIEWED can slip in (FK takes only KEY SHARE) | `SELECT … FOR SHARE` in the trigger or `FOR UPDATE` on the run in the review path (claude-backend + claude-db) |
| d291-2 | #291 | payroll 0020 money signs | no `>= 0` CHECK on payslip/run gross, deduction, employer contribution | add CHECKs in a follow-up migration (claude-db) |
| d291-3 | #291 | payroll 0020 period | `period_start`/`period_end` not forced to a calendar month | CHECK `period_start = date_trunc('month', period_start)` and end = month end (claude-db) |
| d291-4 | #291 | payroll 0020 frozen run | REVIEWED/APPROVED run may still change `approval_request_id`/`calculated_at` (totals are frozen) | freeze them in `payroll_runs_check_status` if audit needs it (claude-backend) |
| d295-1 | #295 | loans 0021 installment → settlement | `loan_installments.eos_settlement_id` has no FK at all (RLS still hides other tenants' rows; integrity only) | `ALTER TABLE loan_installments ADD CONSTRAINT … FOREIGN KEY (tenant_id, eos_settlement_id) REFERENCES eos_settlements (tenant_id, id)` + FK probe (claude-db) |
| d295-2 | #295 | loans 0021 closed loan | `loans_check_status` freezes status + terms only; a COMPLETED / REJECTED / CANCELLED loan may still change `completed_via`, `completed_at`, `decided_at`, `approval_request_id` | freeze all columns once the loan is closed (claude-backend + claude-db) |
| d295-3 | #295 | eos 0021 status columns | no CHECK ties `submitted_at` / `approval_request_id` to `PENDING_APPROVAL`/`CONFIRMED`; installments' `seq <= installment_count` and sum = principal are app-only | CHECKs / trigger in a follow-up migration (claude-db) |
| b119-1 | T-0119 | today board lists | lists capped at 1000 rows; summary counts come from the capped lists | exact `count(*)` queries for the summary on very large companies (claude-backend) |
| b119-2 | T-0119 | today alert schedule | the daily schedule is registered on a company's FIRST board call; a company that never opens the board gets no alerts | register it at tenant creation or from a worker system task (claude-backend) |
| q121-1 | #291 | payroll demo | demo seeds one OWNER (tenant.admin); the requester can never decide, so in the demo the run he sends for approval cannot be approved | seed a second synthetic HR user (hr.admin) who sends; OWNER approves (claude-devops/backend) |
| q121-2 | #291 | payroll GOSI rates | seeded new-law 0.5-pt yearly step-up: confirm which cohort (new vs legacy subscribers) and the rates (rows already `needs_verification`) | claude-research confirm before production; adjust seed rows |
| q121-3 | #291 | payroll part month | absence/unpaid days use wage/30 while proration uses calendar days (31-day month, all-absent new joiner keeps weekend pay) | Owner/research confirm the rule; document it on the payslip |
| q121-4 | #291/#290 | payroll demo walk-through | QA live demo run (browser: calculate → approve → lock → WPS) not done: local Docker engine unresponsive; lifecycle covered by `payroll_db.rs` in CI | run it with w121-2 once Docker is back (claude-qa) |
| b119-3 | T-0119 | today TEAM scope | TEAM = employees under the caller's employee via `manager_id`; `access::Subject.managers` stops at the first manager without a user, so the two can differ in rare chains | one shared "team of" function in people used by both (claude-backend) |
| w121-1 | T-0121w | web payroll contract | built before the T-0121 contract was in `contracts/openapi.yaml`: `payrollApi.ts` goes through one typed cast and `payrollTypes.ts` mirrors the Rust structs | after T-0121 merges: types → `Schemas['…']`, drop the `DraftClient` cast (claude-web, small) |
| w121-2 | T-0121w | web payroll | no real-browser RTL / A4 print check and no run against the real API yet | check with `demo-up` once T-0121 is merged (claude-web / claude-ux) |
| w121-3 | T-0121w | web payroll runs list | month filter is client-side over loaded pages (`RunFilter` has entity + status only) | `month` query on `GET /v1/payroll/runs` (claude-backend) |
| b121-1 | T-0121 | payroll GOSI regime | regime derived from nationality + hire date (new law from 2024-07-03); no per-employee override, GCC nationals treated as NON_SAUDI | `gosi_regime` override per employee + GCC rule, after claude-research verifies (claude-backend) |
| b121-2 | T-0121 | payroll seeded rates | GOSI rates, the 1 500 / 400 SAR floors and the 45 000 SAR cap are the commonly published figures, flagged `needs_verification` | claude-research verifies against GOSI; HR enters a verified version (claude-research) |
| ~~b121-3~~ | T-0121 | CLOSED by T-0169. payroll partly paid leave | only fully unpaid leave types (`pay_bp = 0`, no sick tiers) are deducted; the 75 % / unpaid sick tiers are not | deduct per `pay_breakdown` day tiers (claude-backend) |
| b121-4 | T-0121 | payroll WPS layout | the file follows the SIF EDR/SCR layout; the exact columns differ per bank / Mudad | verify with the pilot's payroll bank spec, add a per-bank format setting (claude-backend + claude-research) |
| b121-5 | T-0121 | payroll employee self-service | payslips are HR-only (`payroll.run.read`, scope ALL); employees cannot see their own payslip yet | `GET /v1/payroll/my-payslips` for APPROVED / LOCKED runs (claude-backend) |
| b121-6 | T-0121 | payroll mid-month changes | a recurring component counts when valid on the last paid day; a contract change mid-month pays the whole month at the contract valid at month end | day-weighted proration across versions (claude-backend) |
| q122-1 | #295 | eos Art. 85 tier boundary | the resignation tier is chosen by `service_days >= min_years × 365`; with a leap day inside, 730 days are reached one day before the 2nd calendar anniversary (e.g. 2023-03-02 → 2025-02-28 gets ⅓) | pick the tier from completed calendar years (`service_period`), keep days only for the pro-rata amount (claude-backend) |
| q122-2 | #295 | eos unit tests | no test for resignation beyond 10 y (12 y = full 9.5 months) and no combined award + leave + loan net case | add both to `rules.rs` tests (claude-backend) |
| q122-3 | #295/#296 | eos/loans demo walk-through | QA live run (browser: loan → payroll deduction → lock → EOS draft → approve) not done: local Docker unresponsive; covered by `eos_loans_db.rs` in CI | run with w122-2 once Docker is back (claude-qa) |
| w122-1 | T-0122w | web EOS / loans contract | built against the UNPUSHED T-0122 backend worktree (Rust structs + `routes/{eos,loans}.rs`): `eosApi.ts` / `loansApi.ts` use one typed cast, `eosTypes.ts` / `loanTypes.ts` mirror the structs | after T-0122 merges: types → `Schemas['…']`, drop the casts; re-check field names (claude-web, small) |
| w122-2 | T-0122w | web EOS / loans | no real-browser RTL / A4 print check and no run against the real API | `demo-up` check once T-0122 merges (claude-web / claude-ux) |
| w122-3 | T-0122 | EOS termination types | no type for Art. 87 "female employee ends the contract within 6 months of marriage / 3 months of childbirth" (full award); only FORCE_MAJEURE covers Art. 87 | add the type + default policy FULL after claude-research confirms (claude-backend) |
| w122-4 | T-0122w | web EOS document | the printable settlement has no amount in Arabic words (تفقيط) and no PDF file (browser print only) | number-to-Arabic-words helper in `packages/i18n` (claude-web) |
| w122-5 | T-0122w | web approvals | the approvals inbox / request page show no EOS or loan details (leave and time have their own detail sections) | `EosApprovalDetails` / `LoanApprovalDetails` like `LeaveApprovalDetails` (claude-web) |
| w122-6 | T-0122w | web loans | no company loan policy (max amount, Art. 92 half-wage cap on the installment) — the backend has no policy, the form only checks the hard limits | policy as data + check on request (claude-backend, then web) |
| w122-7 | T-0122w | web EOS rules | `GET/POST /v1/eos/rules` (rules as data, `needs_verification`) has no admin screen yet | `/admin/eos-rules` page (claude-web) |
| w122-8 | T-0122w | web my loans | "my employee" read from `/v1/leave/me` (as w120-2) | shared `/v1/people/me` (with w120-2) |
| b122-1 | T-0122 | eos service period | unpaid leave (Art. 116 > 20 days) is not deducted from the service days | subtract long unpaid leave via `leave::payroll` (claude-backend + claude-research) |
| b122-2 | T-0122 | eos wage base | recurring payroll components (transport, …) can not be part of the wage base, only contract BASIC / HOUSING / OTHER | expose recurring components through a payroll read helper (claude-backend) |
| b122-3 | T-0122 | loans held installments | an installment held by a run that is never locked stays held (not settled early / by EOS) | release holds of stale open runs, or settle them with a run recalculation (claude-backend) |
| b122-4 | T-0122 | eos → people | confirming a settlement does not end the employment in people (end date / status) | an event `eos.settlement.confirmed` the people module reacts to (claude-backend) |
| b122-5 | T-0122 | eos rules legal check | seeded Art. 84/85/111 defaults are flagged `needs_verification` | counsel review of the defaults + termination-type map (claude-research) |
| q296-1 | #296 | web EOS document | acknowledgement text ("I received the amount above … no further claims") prints unchanged when net is NEGATIVE (employee owes) and is a full-waiver clause | net<0 variant + legal wording check (claude-research → claude-web) |
| w124-1 | T-0124w | web custody / discipline names | holder / employee names come from the 200-employee directory (as w118-2); bigger companies show "Unknown employee" | lookup-by-ids endpoint (with w118-2) |
| w124-2 | T-0124w | web my violations | no "my violations" page for the employee (the API scopes reads, the screen was not in scope) | `/discipline/mine` (claude-web) |
| w124-3 | T-0124w | web EOS clearance | the custody warning on the settlement is read by the web from `/v1/custody/employees/{id}/clearance`; the settlement itself carries no CUSTODY_OUTSTANDING warning (card T-0124 follow-up) | server warning on the settlement (claude-backend) |
| w124-4 | T-0124w | web custody catalog | no asset detail page (history of one asset); the API has `?asset_id=` | `/custody/assets/<id>` (claude-web) |
| q296-2 | #296 | web EOS document | footer cites Art. 87 for every settlement, but only FORCE_MAJEURE maps to it (see w122-3) | cite only the article(s) actually applied (claude-web) |
| b123-1 | T-0123 | letters font | bundled font is a subset crate (Noto Naskh Arabic + Open Sans, regular only) | full OFL Arabic face with bold, vendored with its OFL.txt (claude-backend) |
| b123-2 | T-0123 | letters content | no ID/iqama number or IBAN on letters (worker has no keyring) | keyring in the worker or render in the api (claude-backend + claude-security) |
| b123-3 | T-0123 | letters dates | Gregorian issue date only | Hijri date once an Umm al-Qura library is chosen (claude-backend) |
| b123-4 | T-0123 | letters job | a dead render job leaves an approved letter PENDING | alert + HR "re-issue" endpoint (claude-backend) |
| b123-5 | T-0123 | letters verify | the public verify route shares the sign-in rate-limit bucket | own limiter instance (claude-backend) |
| b123-6 | T-0123 | letters scope | letters only for ACTIVE employees (no experience letter after exit) | allow EXPERIENCE for ended employees (claude-backend) |
| q124-1 | #299 | discipline violation table | the 10 seeded violation types / penalties are reproduced from memory and flagged `needs_verification`; **the Owner must verify them against the official model work regulation before production** | claude-research compares with the official text; HR saves verified rows (Owner sign-off) |
| q124-2 | #299 | eos ← custody | EOS does not call `custody::clearance::outstanding_of` yet: a settlement can be confirmed with un-returned custody | CUSTODY_OUTSTANDING warning on the settlement (claude-backend) |
| q124-3 | #299 | payroll discipline caps | no monthly cap (≤ 5 days' wage of disciplinary deductions per month, Art. 66) and no combined deductions cap (loans + penalties) in payroll | enforce in `calculate_in`, carry the rest to next month (claude-backend + claude-research) |
| q124-4 | #299 | discipline held penalties | a penalty held by a run that is never locked stays held (same as b122-3) | fix together with b122-3 (claude-backend) |
| q124-5 | #299 | custody acknowledge / get | assignment is loaded (404) before the scope check, so an employee with own-scope read can learn whether an assignment id exists in their tenant (UUIDs, same tenant) | check scope first or return 404 for out-of-scope too (claude-backend) |
| d299-1 | #299 | 0022 custody status | `custody_assets.status` ⇄ OPEN assignment kept in step only by Rust (asset row FOR UPDATE); DB does not reject ASSIGNED without an OPEN row or vice versa | trigger / deferred check if drift appears (claude-db) |
| d299-2 | #299 | 0022 violation code | `discipline_violations.violation_code` is free text, no FK to `discipline_violation_types` (types are never deleted) | composite FK `(tenant_id, violation_code)` → `(tenant_id, code)` (claude-db) |
| d299-3 | #299 | 0022 decided violation | trigger does not freeze `approval_request_id`/`decided_at`/`warnings` after decision; `payroll_run_id` may point to an already-LOCKED run | freeze after decision + lock the run row when holding (cf. d291-1) (claude-backend + claude-db) |
| d299-4 | #299 | 0022 penalties jsonb | DB checks only array-of-4 + size; element shape validated only in Rust (fixtures insert `[{},{},{},{}]`) | per-element `kind` CHECK if another writer appears (claude-db) |
| q303-1 | #303 | web custody assign dialog | from an employee, the asset picker lists only the first 200 AVAILABLE assets (one page), no search | searchable picker with paging (claude-web) |
| q303-2 | #303 | web discipline preview | penalty preview calls `/v1/discipline/violations/preview` on every change of the date input (no debounce) | debounce ~300 ms (claude-web) |
| q303-3 | #303 | web custody + discipline | no real-browser RTL check and no run against the real API | QA demo-up run with w121-2 / w122-2 (claude-qa) |
| ux303-1 | #303 | web discipline copy | Arabic number agreement: "خصم أجر {{days}} يوم" / "إيقاف … {{days}} يوم" reads wrong for 2–5 days | i18next plural keys (يوم / يومان / أيام) (claude-web) |
| ux303-2 | #303 | web violation-table dialog | HR must type the category as an English code (`WORK_HOURS`) in a datalist input | select with Arabic labels for known categories, "other" for new (claude-web) |
| ux303-3 | #303 | web custody catalog a11y | row buttons (تسليم / إرجاع / تعديل / استبعاد) repeat per row without the asset name in the accessible name | sr-only asset name after the visible label, as the discipline edit button (claude-web) |
| ux303-4 | #303 | web discipline warning copy | DISCOVERED_OVER_30_DAYS_AGO text is soft ("راجع مدى جواز توقيع الجزاء") vs the Art. 72 time limit | confirm wording with claude-research, then claude-ux copy (claude-web) |
| q306-1 | #306 | letters DB test | PDF test only asserts the `%PDF-` header, not the employee's data | extract text; assert own name/salary present, other tenant's name absent (claude-backend) |
| q306-2 | #306 | hr_letters grants | app_user/app_worker may UPDATE status/pdf/verification_hash; DB does not tie ISSUED to an APPROVED request | trigger check against approval_requests.status (claude-db) |
| q306-3 | #306 | verify rate limit | `/v1/letters/verify` shares the sign-in throttle bucket: one source can lock itself out of login | separate limiter/bucket for public verify (claude-backend) |
| w123-1 | T-0123w | web letters + /verify | no real-browser RTL check, no QR → `/verify/<code>` run against the real API | QA demo-up run once #306 is merged (claude-qa) |
| w123-2 | T-0123w | web letters | no letter detail page (approval timeline / decision note inside the letter) | detail page `/letters/<id>` if HR asks (claude-web) |
| w123-3 | T-0123w | web letter templates | no preview of a template filled with sample data | preview endpoint (claude-backend) + preview pane (claude-web) |
| w123-4 | T-0123w | web a11y sr-only names | sr-only span after a visible label is concatenated without a space by accname ("PDFHR-…"); custody / discipline row buttons use that pattern | switch them to `aria-label` = visible text + name, as letters did (claude-web) |
| s306-1 | #306 | api letters verify throttle | `/v1/letters/verify/{code}` shares the sign-in throttle bucket: verify traffic from a shared NAT (a bank branch) can throttle sign-in from the same source, and vice versa | separate limiter bucket per route class (claude-backend) |
| s306-2 | #306 | web verify page `/verify/<code>` | code sits in the URL path → reverse-proxy/CDN access logs, browser history, Referer (answer is only type + date, low) | `Referrer-Policy: no-referrer` on the verify page; strip/redact path in edge logs (claude-web / claude-devops) |
| s306-3 | #306 | api letters verify | no test asserts the 429 on the verify route and `Cache-Control: no-store` on its 200 | add both to api tests (claude-backend / claude-qa) |
| d306-1 | #306 | 0023 hr_letters definer_read | second A2.4-style exception (definer reads 4 columns of `hr_letters`) | record as an ADR-0002 amendment line (claude-db / claude-security) |
| d306-2 | #306 | 0023 letter PDF | issued PDF (salary, name) stored as plaintext `bytea`; list queries must never select `pdf` | move to files module (S3) or encrypt with tenant DEK (ADR-0013) when available (claude-backend + claude-db) |
| d306-3 | #306 | 0023 closed letters | closed rows (REJECTED/CANCELLED/REVOKED) can still have `approval_request_id`, `decided_at`, `revoked_by_membership_id` (and `template_id` before issue) rewritten | freeze closed rows in the trigger (claude-db) |
| d306-4 | #306 | 0023 revoked letter | no CHECK requires `revoked_by_membership_id` when `status = 'REVOKED'` | add the CHECK (claude-db) |
| d306-5 | #306 | db insert_platform_rows | `UPDATE hr_letters … WHERE tenant_id = $1` sets one hash on every letter of the tenant (fine with one letter, breaks with two) | scope the update by letter id (claude-db) |
| w306-1 | #306 | contract letters inputs | `LetterInput.addressee`/`purpose`, `LetterTemplateInput.title`/`body` length limits only in prose | add `maxLength` (+ `minLength: 1`) to the schema (claude-backend) |
| w306-2 | #306 | web letters PDF download | `downloadLetterPdf` returns `application/pdf` binary | call with `parseAs: "blob"` in openapi-fetch (letters screen card, claude-web) |
| w306-3 | #306 | contract verifyLetter 429 | rate-limit response only in prose | add a `Retry-After` header to the 429 in the contract (claude-backend) |
| o306-1 | #306 | letters font licence | `rust-widgets-font` declares `license = "MIT"` but ships OFL-1.1 font data (its NOTICE says so); cargo-deny only sees MIT, and the crate is a single-maintainer GUI toolkit's font pack | add the OFL fonts (Noto Naskh Arabic, Open Sans) to a third-party notices file + cargo-deny `[[licenses.clarify]]` "MIT AND OFL-1.1" with OFL-1.1 allowed; later vendor the two upstream OFL faces (pinned SHA-256) into `documents` and drop the crate (claude-backend + claude-devops) |
| o306-2 | #306 | demo worker | the local demo (`scripts/demo-up.sh`) starts the api and web but no worker, so letter requests stay PENDING (no PDF) in the demo | start the worker in demo-up with `WEB_ORIGIN=http://localhost:$DEMO_WEB_PORT` + app_worker URL (claude-devops) |
| w311-1 | #311 | contract layout + typing | `PUT /v1/eos/settlements/{id}/custody` sits under the `# --- tenancy` section comment; `CarriedLine.code` / `CustodyItem.category` are free strings (values only in descriptions) | move the path next to the other `/v1/eos/…` paths; make both enums so the web gets exhaustive types (claude-backend) |
| w311-2 | #311 | web UI gap | no web screens yet for EOS custody resolution (`resolveEosSettlementCustody`, override reason) or payslip `carried_forward` / violation `deducted_amount` | web card after #311 merges (claude-web) |
| ux312-1 | #312 | web verify page | a REVOKED letter shows the amber "warning" box; for a bank/embassy checker a revoked letter is simply not valid | use the danger tone (keep the distinct ban icon + "الخطاب مسحوب" heading) (claude-web) |
| ux312-2 | #312 | web request-letter copy | EMBASSY field label "الدولة (السفارة)" asks for a country but the hint example is "سفارة جمهورية فرنسا" | align: label "السفارة الموجّه إليها الخطاب", example "سفارة جمهورية فرنسا" (claude-web, copy by claude-ux) |
| ux312-3 | #312 | web template editor bidi | `templates.editHint` puts `{{employee.name}}` raw inside an Arabic sentence → the braces can render mirrored/split in RTL | render the example through `<Trans>` wrapped in `<Ltr>`/`<bdi>` as the placeholder buttons already do (claude-web) |
| ux312-4 | #312 | web my-letters | "افتح طلب الاعتماد" link is also shown in the employee's own list; confirm `/requests/{id}` opens for the requester, else hide it in self-view | check + hide if forbidden (claude-web) |
| ux312-5 | #312 | web template editor a11y | unknown-placeholder warning is a danger-coloured `role="status"` paragraph not tied to the body field | attach it to the textarea via `aria-describedby` (claude-web) |
| q311-1 | #311 | loans Art. 92 allocate | installments are never split and order is kept: one installment larger than the whole half-wage budget blocks itself and every later one every month (only a warning) | reschedule path (split / re-plan the loan) or HR notice after N carried months (claude-backend) |
| q311-2 | #311 | payroll Art. 66 cap | cap is applied per run, not per calendar month: two runs in the same month (off-cycle) each get the full 5-day cap and half-wage budget | subtract what LOCKED runs of the same month already deducted (claude-backend) |
| q311-3 | #311 | payroll Art. 66 basis | cap uses basic / 30 (T-0124 D6); "wage" in Art. 66/92 may mean the full wage (basic + housing + …) — current choice is the conservative (lower) cap | claude-research confirm the basis; document it on the payslip |
| q311-4 | #311 | eos custody override | 0023 comment says the override reason is "never logged or published", but it is (correctly) written to `audit_events.after_data` | reword the comment ("only in RLS tables + audit") (claude-backend) |
| q312-1 | #312 | web letter PDF download | `saveBlob` calls `URL.revokeObjectURL` synchronously right after `link.click()`; some browsers (older Firefox/Safari) can cancel the download | revoke in `setTimeout(…, 0)` / on next tick (claude-web) |
| q312-2 | #312 | web letters + verify | no real-browser RTL check of the letter screens / public `/verify` and no run against the real API + worker (see o306-2) | QA demo-up run with q303-3 (claude-qa) |
| q312-3 | #312 | web shell bundle | main chunk 491.0 / 500 kB after the letters routes (budget nearly used) | with w119-3 / w118-4 (claude-web) |
| u126-1 | #321 T-0126w | web self-service touch targets | home card footer links (`عرض الكل`, `سجل حضوري`, …) are text-sm inline links, below the 44 px touch target of design-system on a phone-first screen | give `linkClasses` `inline-flex min-h-11 items-center` (or a ghost button) (claude-web) |
| u126-2 | #321 T-0126w | web my payslips on phones | 5-column table scrolls sideways at 320–390 px; for the self-service phone user a card list (month · net · download) reads better | below `sm` render one card per payslip, keep the table from `sm` up (claude-web) |
| u126-3 | #321 T-0126w | Arabic plurals | `{{n}} يوم` / `طلبات … {{n}}` have no Arabic plural forms (يومان، 3 أيام، 11 يومًا) — same convention as leave/eos today | project-wide i18next `_zero/_one/_two/_few/_many/_other` keys for day counts (claude-web, copy by claude-ux) |
| u126-4 | #321 T-0126w | web attendance card | missing "out" punch renders a bare `—`, read by screen readers as "dash" | `Clock` empty state: `—` `aria-hidden` + sr-only "لا يوجد" (claude-web) |
| u126-5 | #321 T-0126w | web home greeting | `أهلاً {{name}}` uses the full four-part Arabic name; long on phones and formal | greet with the first name when the API exposes it (claude-web) |
| u126-6 | #321 T-0126w | i18n | `me.payslips.colPeriod` is unused (period sits under the month) | remove the key in ar + en (claude-web) |
| w126-1 | T-0126w | web self-service menu | "employee-only" menu + home are decided from the session's role codes (`employee`), not from permissions | switch to the session permission list when T-0096 part B exposes it (claude-web) |
| w126-2 | T-0126w | web `/v1/me/*` typing | calls go through a draft cast (shapes agreed with backend-T-0126-ess) until the T-0126 contract block merges | drop the cast, `Schemas['…']` aliases (claude-web, after the backend PR) — DONE in #321 (2026-12-12) |
| w126-3 | T-0126w | web my violations | the shared `ViolationsTable` still loads the 200-employee directory in the self view (one extra call, 403 for an employee) | split the name lookup out of the table (claude-web) |
| w126-4 | T-0126w | web self check-in | today's attendance card is read only (no `POST /v1/me/punch` in T-0126) | check-in / out button when a self-punch endpoint exists (claude-backend → claude-web) |
| w126-5 | T-0126w | web shell bundle | main chunk 494.6 / 500 kB after the self-service nav + home switch | with q312-3 (claude-web) |
| L127-1 | T-0127 | LEGAL discipline seed | `late_15_impact` = 5/10/15/20 %; official Annex 1 row 2 = warning / 15 % / 25 % / 50 % | fix `DEFAULT_TYPES` row (claude-backend), Owner sign-off |
| L127-2 | T-0127 | LEGAL discipline seed | `absence_day` = 2/3/4 days/dismissal; official row 11 = 50 % / 1 / 2 / 3 days (+ absence wage), no dismissal | fix row (claude-backend) |
| L127-3 | T-0127 | LEGAL discipline seed | `early_leave_15` 4th step 50 %; official row 8 = 1 day | fix row (claude-backend) |
| L127-4 | T-0127 | LEGAL discipline seed | `late_60` merges rows 5 and 6; row 6 (with impact) = 30 % / 50 % / 1 / 2 days + late-minutes wage | split into `late_60_no_impact` / `late_60_impact` (claude-backend) |
| L127-5 | T-0127 | LEGAL discipline seed | official rows 7, 9, 10, 12–16 missing; Art. 66 kinds "withhold/defer raise" and "defer promotion" missing | add rows + 2 penalty kinds (claude-backend + claude-db) |
| L127-6 | T-0127 | LEGAL discipline seed | `smoking_prohibited_area`, `misuse_company_equipment`, `assault_colleague` UNVERIFIED (Annex 1 parts 2–3 not read) | claude-research re-fetch S5 (O2) |
| L127-7 | T-0127 | LEGAL discipline money | penalty %, daily wage and Art. 70 caps on basic/30; Art. 2 "wage" = actual wage | counsel picks basis; make it a setting (with q311-3) |
| L127-8 | T-0127 | LEGAL discipline Art. 69 | discovery > 30 days is only a warning; no check of 30 days from investigation end to decision | block (or override with reason) + decision deadline (claude-backend) |
| L127-9 | T-0127 | LEGAL discipline Art. 72 | no grievance step (30 d to file → employer decides in 15 d → court 30 d) | grievance flow card (claude-backend + web) |
| L127-10 | T-0127 | LEGAL discipline Art. 68 | repeat counted by occurrence date in 180 d incl. PENDING; law = 180 d since notification of the previous penalty | count APPROVED (notified) penalties by notification date (claude-backend) |
| L127-11 | T-0127 | LEGAL payroll Art. 93 | GOSI employee share excluded from the half-wage cap; literal Art. 92/93 text counts it | subtract GOSI share from the budget; counsel confirm (claude-backend) |
| L127-12 | T-0127 | LEGAL eos wage base | default `wage_components` Basic + Housing; Arts. 2/84 = last actual wage (all cash allowances) | default to all cash components (claude-backend), counsel confirm |
| L127-13 | T-0127 | LEGAL eos Art. 85 | exactly 5.00 years of service → 2/3; text "not more than five" → 1/3 | tier compare `>` for 5 years (claude-backend) |
| L127-14 | T-0127 | LEGAL citations | code cites Art. 66 (→70), Art. 72 (→69), Art. 92 (→93) incl. API value `ART_92_HALF_WAGE_CAP` | fix comments; contract value via deprecation (claude-backend) |
| t128-1 | T-0128 | LEGAL-CONFIRM payroll Art. 93 | the GOSI employee share now counts INSIDE the half-wage cap (orch decision 4, literal Arts. 92/93 reading, MEDIUM) | counsel confirms or the share is taken out again (T-0003) |
| t128-2 | T-0128 | discipline Art. 68 notification | `notified_at` = the approval time (decision published to self-service); no way to record a later written delivery (registered mail / refusal) | HR "notified on" field + audit (claude-backend + web) |
| t128-3 | T-0128 | discipline seed | tenants seeded before T-0128 keep the old table (`late_60`, wrong rows); seeding runs once per tenant | a "sync unverified defaults" action for rows still `needs_verification` (claude-backend) |
| t128-4 | T-0128 | eos rules stored | rules versions stored before T-0128 keep Basic + Housing and the 5-year tier without `exceeding` | HR saves a new rules version, or a one-off migration of unverified versions (claude-backend + claude-db) |
| t128-5 | T-0128 | web discipline copy | UI copy still says "similar violations within 180 days"; the count is now "penalties notified within 180 days" (Art. 68); no UI for WITHHOLD_RAISE / DEFER_PROMOTION beyond the label | copy + step editor review (claude-ux + claude-web) |
| t131-1 | T-0131 | LEGAL discipline notice | the employee sees his violations (type, date, penalty, status) in self-service, without HR's investigation notes; what he must be told IN WRITING (the charge, the investigation result, the penalty, his right to answer / grievance) and whether the self-service view counts as that notice is unconfirmed | confirm with the lawyer (T-0003) |
| t131-2 | T-0131 | discipline notes vs. manager | a MANAGER (approver) still reads his reports' investigation notes through the HR endpoints; an HR role linked to an employee still reads his own (holds `violation.record` on himself) | **DECIDED (claude-orch, 2026-12-12, via claude-qa review #331):** an HR user linked to an employee record must be excluded too — no notes about his OWN violation on any path (single, `employee_id` list, company-wide list); small follow-up card (claude-backend). Manager scope stays unchanged. |
| q322-1 | #322 | discipline Art. 68 window bound | the prior-penalty count uses `BETWEEN occurred_on − 180 AND occurred_on` (inclusive), so a penalty notified exactly 180 days before still counts; Art. 68 says "fewer than 180 days" | lower bound `> occurred_on − 180` + a boundary test (claude-backend) |
| d334-1 | #334 T-0130 | migrations AREA.md | the 0027 row names only `alerts.hr_alert.receive`; the migration also adds `alerts.notification.read_own` | add it to the row (claude-backend) |
| d334-2 | #334 T-0130 | db test registry | in `db/tests/common/mod.rs` the `notifications` entry sits between the role comment and the entry it describes | move the entry above the comment (claude-backend) |
| d334-3 | #334 T-0130 | notifications retention | runtime roles have no DELETE, and nothing purges old or read notifications, so the table only grows | a retention job (for example, read rows older than N days) run through a definer function + a policy decision (claude-db + orch) |
| t129-1 | T-0129 | reports performance | leave report computes balances per employee × type (several queries each); attendance report computes every day on read; fine for hundreds of employees, slow near the 10 000 cap | batch balance queries / cache monthly attendance totals (claude-backend) |
| t129-2 | T-0129 | reports scope of payroll | payroll report counts payslips of employees in the CURRENT department / scope, not the department at run time | snapshot org unit on the payslip (claude-backend + claude-db) |
| t129-3 | T-0129 | reports export size | xlsx built fully in memory (no constant_memory mode) | stream with rust_xlsxwriter constant_memory if exports grow (claude-backend) |
| q323-1 | #323 T-0126 | self-service violations privacy | `/v1/me/violations` returns the full `Violation` (incl. `investigation_notes`) and PENDING_APPROVAL rows to the employee | decide (claude-ux + claude-research) what the employee sees; slimmer `MyViolation` view (claude-backend + claude-web) |
| q334-1 | #334 T-0130 | notification names vs. later scope | the list reads the employee's name live with no re-check of the reader's CURRENT scope; an HR officer moved to another entity still sees names in his older alerts | re-check `covers` on read, or accept (claude-backend) |
| q334-2 | #334 T-0130 | params `request_type_code` | checked with `is_code` (any number of digits), not `is_enum_code`; a company-defined code could carry a long number | accept (admin-defined) or cap digits (claude-backend) |
| q334-3 | #334 CI | hidden test suites | `cargo test --workspace` stops at the first failing test binary, so later DB suites never run and a red run hides more failures | add `--no-fail-fast` in the rust job (claude-devops) |
| q334-4 | #334 T-0130 | who changes alert settings | `platform.settings.update` has no default role (owner only), so HR admins see `/admin/alerts` read-only | confirm intent (claude-orch) |
| d332-1 | #332 T-0129 | reports per-row queries | the leave balances report (`balance_of` for each employee × type) and the EOS liability report (`annual_available_x100` for each employee) make one query per row; with the 10 000 roster cap that is tens of thousands of round-trips in one transaction | set-based reads, or large exports as an async job under ADR-0010 (claude-backend + claude-db) |
| d332-2 | #332 T-0129 | reports roster plan | the optional filters (`$4::uuid IS NULL OR …`) can make Postgres use a generic plan that skips `employees_legal_entity` / `employees_org_unit`; fine at today's sizes | EXPLAIN on a tenant with more than about 50k employees; split the query if needed (claude-db) |
| ux343-1 | #343 T-0133 | i18n ar/eos.json `warning.CUSTODY_WAIVED` | "تُنوزل عن بعض العهد…" is a stiff passive form an HR user stumbles on | "تم التنازل عن بعض العهد غير المسلّمة بسبب مكتوب ومسجّل." (claude-web) — **DONE T-0137** |
| ux343-2 | #343 T-0133 | i18n ar/discipline.json `record.discoveredHint` | hard-codes "30 يومًا" while the error uses `{{days}}` — will drift if the window changes | pass `{{days}}` (DISCOVERY_WINDOW_DAYS) to the hint too — OPEN (T-0137): the API does not expose the window; needs claude-backend to publish it |
| ux343-3 | #343 T-0133 | i18n ar eos/payroll new keys | tanween spelling mixed in the same files (مبلغاً/فارغاً/تلقائياً/يدوياً vs فارغًا/يومًا) | one style across locales — tanween on the letter before alef (مبلغًا) as in the rest of ar/* — **DONE T-0137** |
| ux343-4 | #343 T-0133 | web EosCustodySection charge input | the "بلا خصم: يلزم سبب التنازل." helper under an empty amount is not in `aria-describedby` (only the error is); placeholder carries instruction | give the helper an id and reference it when there is no error — **DONE T-0137** |
| ux343-5 | #343 T-0133 | web EosSettlementPage "انتقل إلى قسم العهد" | text-link button inside the alert has no min height → touch target below 44px (design-system) | `min-h-11` / use `Button variant="link"` — **DONE T-0137** |
| ux343-6 | #343 T-0133 | i18n ar/payroll.json `carried.runSummary` | "لدى {{n}} موظف" — count agreement (same family as ux276-1) | i18next Arabic plurals with `count` — **DONE T-0137** |
| u329-1 | #329 T-0130w | alert settings focus | removing a lead-day row drops focus to `<body>` (its button disappears); adding a row does not move focus into the new input; a failed client validation does not focus the first invalid field | move focus to the previous/next row's input, the new input, the first error (claude-web) |
| u329-2 | #329 T-0130w | alert switches target | the native `role="switch"` checkboxes are 20 px (`size-5`); the label is clickable but the design-system target is 44 px | pad the row/label into a ≥44 px hit area or use the shared Switch primitive (claude-web) |
| u329-3 | #329 T-0130w | notification copy | `since_zero` reads «منذ اليوم» (awkward Arabic); `within_zero` «اليوم» doubles with the `_TODAY` sentences | `since_zero` → «اليوم» / «منذ أقل من يوم»; drop the unreachable zero forms (claude-ux + claude-web) |
| u329-4 | #329 T-0130w | bell dropdown loading | the menu's loading state shows only «جارٍ التحميل…» without the «آخر الإشعارات» header and borrows `page.loadingMore` | header + `LoadingState` like the Suspense fallback (claude-web) |
| b339-1 | #339 T-0132 | api lib `demo` module | `pub mod demo` (+ `sqlx`/`chrono` moved from dev- to normal deps) ships in the production `api` artifact although only the `demo-seed-*` bins and a test use it | gate behind a `demo` cargo feature enabled only for the seed bins/tests (claude-backend) |
| b339-2 | #339 T-0132 | demo payroll_officer role | the custom role + its grants are written by raw SQL in `api::demo::seed_roles`, not through an access service → no access-change audit row for that role | create/align it through an access roles function with `AccessChangeLog` (claude-backend) |
| b339-3 | #339 T-0132 | demo-seed-payroll-lock | a REVIEWED run whose approval ended REJECTED/CANCELLED waits the full deadline and reports "worker not applying" | fail fast with a distinct message when the request is terminal but not APPROVED (claude-backend) |
| u329-5 | #329 T-0130w | bell top-bar reflow | one more icon in the top bar (date + API status + bell + language + account); not checked at 320 CSS px (code-reading review only) | check 1.4.10 reflow at 320 px; hide TodayDate under `sm` if it wraps (claude-web / claude-qa) |
| q343-1 | #343 T-0133 | web discipline Art. 69 early check | the client-side 30-day check uses the browser's civil "today"; near midnight it can differ by a day from the server (server still decides, 422 mapped) | use the tenant time zone for `today` if users report it (claude-web) |
| q341-2 | CI (seen on #341) | flaky test `jobs/tests/kill_recovery.rs:428` `qa5_retry_and_backoff_boundaries` | "attempt 1: backoff 23.997816 s" — the DB clock vs. the test clock differs by a few ms at the lower bound; failed once on run 48996079497, green on re-run | fix in #334 @ 98dbc65 (claude-orch) |
| q341-1 | #341 T-0129w | web reports nav | the "Reports" nav link is shown to every user; one with no report permission lands on the empty/denied catalog | hide the link when `GET /v1/reports` is empty / no report permission (claude-web) |
| ~~t167-1~~ CLOSED by T-0168 | T-0167 | payroll report Excel | `reports/src/payroll.rs` writes the "by pay item" sheet with the raw line code (`Cell::text(&c.code)`); the report screen now shows names | use `payroll::payslip_pdf::line_label` (+ company component names) in the xlsx (claude-backend) |
| t167-2 | T-0167 | entry type codes vs company components | a company recurring component may use an entry-type or loan/penalty code (BONUS, LOAN_INSTALLMENT…): the PDF prints the company's name, the screen the shared name | reserve those codes in `components.rs` + web `validateComponent`, or name components on screen from the API (claude-backend + claude-web) |
| ~~t167-3~~ server part CLOSED by T-0168 (`component_names` on one payslip; web shows it in W1) | T-0167 | on-screen payslip company components | the payslip API has no component names, so the screen shows a company component readable (`PHONE`) while the PDF prints «بدل الهاتف» | add `name_ar/name_en` to payslip lines or a names map in the payslip response (claude-backend, contract) |
| t167-4 | T-0167 | contract text | `RunEntryInput.code` doc still says nothing about the default (`OTHER_ADDITION` / `OTHER_DEDUCTION`); left unchanged so openapi.yaml + the generated client did not need regenerating without cargo | update the doc comment and regenerate on the next payroll contract change (claude-backend) |
| t167-5 | T-0167 | entry note length | the web caps the note at 200 characters, the server at 500 | align (one number) (claude-web) |
| t168w-1 | T-0168 W1 | focus after a dialog closes | dialogs opened from state (no Radix trigger) drop the focus to the page; fixed in the shared `approvalsUi.FormDialog` only | same `onCloseAutoFocus` in the other dialogs, best in `ui/dialog.tsx` (claude-web) |
| t168w-2 | T-0168 W2 | handover page in a real browser | 390 px, keyboard order and the long list were checked by tests and CSS only | look at it once at 390 px with 60+ people (claude-qa / claude-ux) |
| ~~q398-1~~ CLOSED by T-0180 (#412: refused on the server, with tests; seen again for T-0170 part 3) | #398 T-0167 | entry "other" note | the note for OTHER_ADDITION / OTHER_DEDUCTION is required by the form only; the API (and the server default for an empty code) saves "other" without a note | require the note server-side for OTHER_* (claude-backend) |
| ~~q398-2~~ CLOSED by T-0180 (#412: refused on the server, with tests; seen again for T-0170 part 3) | #398 T-0167 | entry codes vs calculation codes (server) | the form now offers only listed types, but the API still accepts any pattern-valid code, e.g. a DEDUCTION coded ABSENCE / LATE counts as "pay not earned" in `calc::wage_due` (Art. 93 base) | refuse calculation/system codes for ADDITION / DEDUCTION in `check_entry` (claude-backend) |
| q398-3 | #398 T-0167 | name lists in two places | web `ENTRY_TYPES` + `line.*` and PDF `ENTRY_LABELS` are kept in sync by hand; no test compares them | a cross-check test (export the PDF list or a shared JSON) (claude-web + claude-backend) |
| q399-1 | #399 T-0169 | GOSI on unpaid sick days | the GOSI employee/employer share stays on the full contribution wage (basic + housing) in a month with unpaid or 75 % sick days (same as unpaid leave today) | confirm the GOSI rule for unpaid days, then adjust both together (claude-research, then claude-backend) |
| ~~q399-2~~ CLOSED by T-0168 (by-item sheet and screen data carry the name) | #399 T-0169 | sick line in the payroll report | the payroll report shows totals only, so SICK_LEAVE_REDUCED is inside "deductions" with no own column or name (screen and PDF do name it) | add a per-code breakdown or a sick column if HR asks (claude-backend) |
| q399-3 | #399 T-0169 | tier place before hire | days of a tiered leave before the hire date are not deducted but still take tier places (`tier_days_in` counts from the leave's start) | refuse leave before hire at submission, or start the place at the hire date (claude-backend) |
| q400-1 | #400 roadmap | stale lines | roadmap still says T-0169 "being built" (merged #399); BOARD gives T-0149 a dependency on T-0144 that the roadmap's "Needs" column omits | refresh both at the next roadmap edit (claude-orch) |
| q400-2 | #400 T-0179 | Gulf citizens in "In" scope | the scope lists Gulf citizens as "In" while "To check" marks the rule UNVERIFIED and off | keep it in "In" only behind research part 0; until then no change from today's result (claude-research) |
| q400-3 | #400 T-0179 | two open notes for one fault | `payroll/src/gosi.rs` doc already sends "override per employee and GCC nationals" to the backlog, besides b121-1 | close the gosi.rs note and b121-1 together when T-0179 lands (claude-backend) |
| q400-4 | #400 BOARD | role column | the 15 new rows list db + backend + web only; part 0 of several cards is claude-ux or claude-research | add the part-0 role on the rows (claude-orch) |
| q400-5 | #400 T-0177 | repayment in the bank file | the AC keeps wage-based results equal with and without the repayment, but does not say in which WPS field the repayment goes | add it to "To check" with b121-4 / b169-7 (claude-research) |
| q400-6 | #400 | hash list not cross-checked | the 58 new lines of `.github/scripts/private-content.sha256` were not compared with the private repo; only the green private-paths job was seen | next private sweep (claude-security) |
| s489-1 | #489 T-0224 | no guard against Docker Hub coming back | nothing fails if a new CI/image line names a bare Docker Hub image (`postgres:…`, `docker.io/…`) again | a static test over ci.yml/perf.yml/Dockerfiles/compose files: every image = allowed registry + `@sha256:` (claude-devops) |
| s489-2 | #489 T-0224 | card wording | AC "the guard scripts are unchanged" — the restore-drill extraction in ci.yml did change (prefix-aware, same equality rule, reviewed as equally strict) | word the AC as "rules kept, names changed" next time (claude-devops) |
| s489-3 | #489 T-0224 | local dev still on Docker Hub | `infra/docker/docker-compose.yml` still names Docker Hub images (same digests) → local `up` can hit the same refusal | move it to the same sources when next touched (claude-devops) |
| q494-1 | #494 T-0170 | Arabic line names not compared by qa | the new test holds screen and PDF names (ar + en) together, but qa did not run vitest locally (low memory); ci-gate green at b4b7c065 is the proof | none unless the test is ever skipped (claude-web) |
| q498-1 | #498 T-0218 | overtime words live twice | the PDF steps are typed in `payslip_pdf.rs`, the screen's in `payroll.json` (`overtime.*`); equal today, no test ties them | a test that reads the i18n JSON and compares, or one source (claude-backend) |
| q498-2 | #498 T-0218 | hand-written Arabic plurals | `days_word` / `hours_word` copy the plural rules by hand; equal to the screen for 30 days / 8 and 9.6 h | cover with the q498-1 test (claude-backend) |
| q498-3 | #498 T-0218 | negative minutes | a negative `quantity` on an overtime line would print `-2:-30`; none is produced today | print the sign once if such lines ever come (claude-backend) |
| q498-4 | #498 T-0218 | PDF unseen, size unmeasured | ignored tests `the_longest_file_fits` and `write_sample_payslips` not run: 200 explained payslips and the look of the PDF unseen | run both once on a machine with memory (claude-qa) |
| q495-1 | #495 T-0218 | fixed example in two languages | the settings example (190.42 / 158.68, 8 / 9.6 h) is typed in `admin.json`; equal to the server test today, nothing ties them | a test that compares with the `calc.rs` example, or the words name the source (claude-web) |
| q495-2 | #495 T-0218 | "sent" covers approved | the confirmation puts sent and approved runs in one line ("refused at the lock if anyone's pay differs"); true today | name the approval step if the server ever refuses there (claude-web) |
| q495-3 | #495 T-0218 | tests not run by the reviewer | `settings.test.tsx`, `overtimeExplanation.test.tsx`, `lateChanges.test.tsx` not run locally (low memory); PR CI `node` + `e2e` green at 77742f7d | run once on a machine with memory (claude-qa) |
| ~~q505-1~~ CLOSED by T-0227 (#532) | #505 T-0202 | loan button without the loan right | `fixOf` gives the LOAN reason a button to `/loans/<id>` without checking any loans permission; a payroll reader without it gets a page that refuses | show the "somebody with access repairs it" line unless a loans right is held (claude-web) — **DONE (T-0227)** |
| ~~q505-2~~ CLOSED by T-0227 (#532) | #505 T-0202 | request button for any reader | a reason with `approval_request_id` always links the request, whether or not this user may open it | same rule as q505-1 for the approvals read (claude-web) — **DONE (T-0227)** |
| ~~q505-3~~ CLOSED by T-0227 (#532) | #505 T-0202 | coming month from the URL | `?month=2099-01` passes `readMonthQuery` (only the picker has `max`), so the page asks the server for a check of a coming month | clamp the query month to this month in `MonthOfEntity` (claude-web) — **DONE (T-0227)** |
| q505-4 | #505 T-0202 | tests not run by the reviewer | `month.test.tsx` etc. not run locally (no node_modules, low memory); PR CI `node` + `e2e` + ci-gate green at 4ac10f69 | run once on a machine with memory (claude-qa) |
| q496-1 | #496 T-0207 | pay run locked, sheet open | an approval then changes only the live sheet: no difference row, the deduction already paid has no trace (`short_absence.rs:519`, `decide` :854); the preview warns, nothing else does | a difference or a flag on the day once the run is locked (claude-backend, with T-0149 part 3) |
| q496-2 | #496 T-0207 | payroll still deducts approved hours | by design until T-0149 part 3 (`ComputedDay::result` without the absence); a company that deducts late minutes deducts approved ones | do not ship slice 1 to customers without part 3, or show the sentence on the request (claude-orch) |
| q496-3 | #496 T-0207 | excused counts the grace | back 10 min late after an approved 08–10: `excused_minutes` = 130, the 10 grace minutes are shown as covered (`compute.rs` test `came(10,10)`) | count only the approved span in `excused` (claude-backend) |
| q496-4 | #496 T-0207 | absence kept under a later leave/holiday | a leave or holiday approved later on the same day leaves the APPROVED absence counting in the month limit | free its minutes when the day stops being a work day (claude-backend) |
| q496-5 | #496 T-0207 | untested shapes | night shift over midnight, weekly-hours pattern with an absence, effect PAY_RUN_CLOSED, PDF/Excel without covered minutes (card says so) | add DB tests (claude-qa / claude-backend) |
| q496-6 | #496 T-0207 | tests not run by the reviewer | nothing compiled or run locally (low memory); PR CI was pending at 284701d6, `rust` red only for the gapless migration number | look at the scratch-branch full run before integration/0051-0054 joins main (claude-orch) |
| s508-1 | #508 T-0210 | draft cap is count-then-insert | `drafts::create` counts open drafts then inserts without a lock; parallel creates can pass `MAX_OPEN` (100) by a few | take a tenant advisory lock (or lock the count) before the insert (claude-backend) |
| s508-2 | #508 T-0210 | deletion rests on one schedule row | ended drafts are unreadable at once (every read filters `expires_at > now()`), but the ciphertext stays until the nightly job; the schedule is only written on a draft create | also register the schedule on update/list, or a global sweep; alert when ended rows are older than 2 days (claude-backend) |
| s508-3 | #508 T-0210 | tenant offboarding list | `employee_drafts` (FK to tenants, no cascade) — not checked whether the tenant purge / export lists name it | add it to the purge and PDPL export lists if they are explicit (claude-db) |
| s508-4 | #508 T-0210 | print parts PAY / IDENTITY_NUMBERS on the base right | both need only `people.employee.read` (same as the screen today); PDPL minimisation would want a narrower right for pay and ID numbers | decide in a rights card; until then the print audit names the parts (claude-security) |
| s508-5 | #508 T-0210 | summary not one snapshot | the summary reads facts, employee and each part in separate transactions; a change in between gives a mixed paper | one REPEATABLE READ tx if the services allow (claude-backend) |
| s508-6 | #508 T-0210 | migration comment stale | `0053_employee_drafts.sql` header still says "claude-db sign-off pending" | update the comment in the next migration-area touch (claude-db) |
| s508-7 | #508 T-0210 | tests not run by the reviewer | `drafts_db.rs`, `reports_db.rs` summary test, isolation registry not run locally (no cargo, low memory); PR `rust` red on the migration-number gap, its log not visible while the run was in progress | read the scratch-branch rust run before the integration merge (claude-qa) |
| q568-1 | #568 T-0237 | premium is today's policy, not the month's | `overtime_premiums` resolves the policy covering him now; a recalculated earlier month takes a later policy's rate (never below 1.5; `outdated` flags open runs) | resolve as of the run's month if policies get dates (claude-backend) |
| q568-2 | #568 T-0237 | one bad stored rule stops a whole run | `resolve` turns undecodable `rules` JSON into a 500, so a pay run of every employee fails, not only the covered ones | fall back to the legal rate + a warning for that employee (claude-backend) |
| q568-3 | #568 T-0237 | read writes the default unaudited | `list` (read right only) writes the default policy row via `ensure_default` without an audit event | audit it as a system write, or note it in the card (claude-backend) |
| q568-4 | #568 T-0237 | correction window on server date | `check_policy` uses `module.today()`; a request near midnight in Riyadh vs UTC may land one day off the window | use the company's local date (claude-backend) |
| q568-5 | #568 T-0237 | tests not run by the reviewer | nothing compiled or run locally (low memory); PR CI green at b116147e; merge onto 57a63939 had only a notebook conflict, main CI after push is the proof | read main's rust/isolation run after the push (claude-qa) |

## Log
- 2026-12-11 created by claude-orch.
- 2026-12-12 claude-backend (T-0128): LEGAL lines of T-0127 fixed in code — L127-1…L127-5 (table rows + 2 kinds),
  L127-8 first half (Art. 69 discovery → 422), L127-10 (Art. 68 by notification), L127-11 (GOSI in the Art. 93 cap,
  see t128-1), L127-12 (EOS base), L127-13 (5-year boundary), L127-14 (article numbers). Still open: L127-6, L127-7,
  L127-8 second half (30-day decision deadline), L127-9 (grievance).
- 2026-12-12 claude-ux (T-0129w UX sign-off, PR #341 @5c92165c):
  - ux129-1 eos.serviceValue "{{years}} سنة و{{months}} شهر و{{days}} يوم" ignores Arabic number agreement (3 سنوات/أشهر/أيام) → use count.* plural keys. — **DONE T-0137**
  - ux129-2 count.days_zero "لا أيام" reads awkwardly → "لا توجد أيام". — **DONE T-0137**
  - ux129-3 leave.pending "معلّق" is ambiguous (suspended?) → "قيد الاعتماد", matching "بانتظار الاعتماد" elsewhere. — **DONE T-0137**
  - ux129-4 filters.defaultHint does not say what the default is → name it per report ("اليوم" / "آخر 30 يوماً"…). — **DONE T-0137**
  - ux129-5 payroll month shown raw ("2026-12") in run picker + ReportMeta → month name via date formatters (Hijri pair, rule 9). — **DONE T-0137** (Gregorian month name like the payroll screens; no Hijri pair, a payroll month spans two Hijri months — T-0137 D1)
  - ux129-6 BarChart labels `truncate` hide long department names for sighted users → wrap to 2 lines or add title. — **DONE T-0137**
  - ux129-7 ReportMeta has role="status" on static text → drop the live region (re-announced on every filter change). — **DONE T-0137**
  - ux129-8 loans.kindName.ADVANCE "سلفة مقدمة من الراتب" vs catalog line "السلف المقدمة" → one term in both. — **DONE T-0137**
  - s339-1 (PR #339 T-0132, claude-security) demo-seed bins guard only on APP_ENV=local → also refuse a non-loopback DATABASE_URL host.
  - s339-2 (PR #339) `pub mod demo` ships in the release api lib (unused by routes) → gate behind a `demo` cargo feature / own crate.
  - s339-3 (PR #339) demo payroll_officer role + membership_roles written by raw SQL, unaudited → acceptable for local demo only; never reuse outside demo.
  - ux134-1 (PR #348 T-0134, claude-ux) lazyNamespace.test covers only `me` → one parametrised test over every LAZY_NAMESPACES hook (no module renders raw keys after its chunk loads).
  - ux134-2 (PR #348) check-bundle-budget entry/preload regex assumes base `/assets/` → read Vite's `.vite/manifest.json` instead (fails loudly today, not silently).
  - ux134-3 (PR #348) `use<Module>Translation` adds bundles during render (idempotent, OK) → a shared `useLazyNamespace(ns, resources)` helper so 13 copies cannot drift.
- T-0134 (claude-web, 2026-12-12) web bundle follow-ups:
  - w134-1 i18next keeps the `resources` object by reference → `addResourceBundle` mutates the shared `@datropix/i18n` export (registrations leak across i18next instances/tests) → `createI18n` passes a copy.
  - w134-2 start-up JS is still ~495 kB (React 218 + shell 161 + shared 115); real cuts need behaviour review: lazy Radix dialog/menu content behind the shell triggers, tailwind-merge alternative → own card if start-up budget (545 kB) gets tight.
  - w134-3 `src/app/routing.test.tsx` (company page heading, nav link) times out locally on an 8 GB machine also on clean main (1 s findBy on a cold lazy import); CI green → raise findBy timeout if CI starts flaking.
- PR #348 T-0134 (claude-qa, 2026-12-12) review follow-ups:
  - q348-1 the MSW build guard matches only msw's own "[MSW]" string → also match a project-owned marker in `mockApiClient.ts` so an msw upgrade cannot silently disable it (claude-web).
  - q348-2 `check-bundle-budget.js` counts a modulepreload file missing from dist/assets as 0 bytes (`?? 0`) → fail the build instead (claude-web).
- PR #354 T-0137 (claude-ux, 2026-12-12) copy follow-ups:
  - ux354-1 payroll `carried.runSummary_zero` unreachable (shown only when count > 0) and reads oddly before an amount → drop it or end without «مجموعها».
  - ux354-2 EOS liability service «0 سنة و9 أشهر…» → omit zero parts (ar + en).
  - ux354-3 `useMonthLabel` is Gregorian only; ux129-5 asked for the Hijri pair (rule 9) → shared month-pair formatter.
  - ux354-4 report default hints lack their anchor («قبل 11 شهرًا» / «من السنة نفسها») → name «في تاريخ» / «السنة الحالية» (ar + en).
  - ux354-5 «أول الشهر الذي فيه أمس» stiff → «ليبدأ من أول شهر الأمس».
- T-0137 (claude-web, 2026-12-12) copy polish follow-ups:
  - w137-1 tanween spelling differs between ar/* files (admin, approvals, auth, common, letters, loans, me, today use «اً»; custody, discipline, leave, people, time, and now eos/payroll/reports use «ًا») → one sweep to «ًا» when no web PR is open on those files (claude-web).
  - w137-2 ux343-2 still open: the Art. 69 discovery window (30 days) is not in the API → publish it (claude-backend) so the discipline hint and the date `min` read it instead of the web constant.
- PR #354 review (claude-qa, 2026-12-12):
  - q354-1 `ReportMeta` lost `role="status"` → the period/as-of line is no longer announced after a filter change; confirm with claude-ux whether a live region is wanted (claude-web).
  - q354-2 `eos.serviceYears_many` reads «11 سنة» (no tanween «سنةً»), unlike months/days «شهرًا/يومًا» → align (claude-web).
- PR #353 review (claude-qa, 2026-12-12):
  - q353-1 Approvals cancel guards are wired by hand in each engine (api routes + discipline). A future engine that calls `approvals::requests::cancel` without them would bypass the T-0136 rule → move the guards into a registry inside the `approvals` crate (claude-backend).
  - q353-2 `hide_own_notes` is called in each endpoint (record/get/list) rather than when `Violation` is built → add a test that lists every response carrying `Violation`, so a new endpoint cannot skip it (claude-backend).
- PR #353 web/i18n review (claude-ux, 2026-12-13, APPROVE on 6783fa2):
  - ux136-1 Cancel dialog keeps submit enabled after OWN_VIOLATION_CANCEL → disable it or hide «إلغاء الطلب» when the request is about the caller (claude-web).
  - ux136-2 `discipline:record.error.ownRecord` ar masculine imperative «اطلب ذلك» → neutral «يمكن لزميل آخر في الموارد البشرية تسجيلها» (claude-web).
  - ux136-3 `approvals:detail.ownPenaltyCancel` ar «يمكن لزميل آخر … ذلك» → «يمكن أن يلغيه زميل آخر في الموارد البشرية» (claude-web).
  - ux136-4 en term drift «about yourself» / «concerns you» / «your own employee record» → one phrase (claude-web).
  - ux136-5 tests: add ar render of notesHidden + CancelDialog test for OWN_VIOLATION_CANCEL (claude-web).
- PR #361 / #362 reviews (claude-qa, 2026-12-13):
  - q361-1 T-0138 card: "demo-down leaves no api/worker process" still unverified → check once the stop logic is fixed (claude-orch).
  - q362-1 the live Keycloak suite is not in CI, so a realm that Keycloak cannot import stays green → run it nightly or on `infra/keycloak/**` changes (claude-devops; same as security s362-3) — **DONE in PR #362**.
- PR #362 T-0139 security review (claude-security, 2026-12-13, APPROVE on 6baefa67; merge after QA live L0–L9):
  - s362-1 Realm and API must be deployed together; fix the README "realm first" wording (claude-devops). Detail: private report. — **DONE in PR #362**
  - s362-2 (pre-existing, P1) Tighten when second-factor enrolment is allowed (claude-devops + claude-security). Detail: private report.
  - s362-3 Live Keycloak suite into CI, nightly or path-triggered (claude-devops/claude-qa). — **DONE in PR #362**
- PR #362 follow-ups BL-1 to BL-5: see the private delta review 2026-12-13_0500.
- PR #361 T-0138 delta (claude-qa, 2026-12-13, APPROVE by reading on 9517ef45):
  - q361-2 Windows stop matches the binary path, not the instance: worktrees sharing one CARGO_TARGET_DIR stop each other's api/worker → also match port or DB url (claude-devops).
  - q361-3 Linux `pkill -P` stops children only (npm → sh → node vite) → kill the process group (claude-devops).
- PR #373 T-0142/T-0143 (claude-qa, 2026-12-13, APPROVE on 61f4a492):
  - q373-1 Run calculated before an objection and locked after it still deducts (in T-0140).
  - q373-2 Final settlement ignores penalties and refunds (in T-0140).
  - q373-3 A refund reserved by a run that is never locked stays reserved (same trade-off as loans).
  - q373-4 Web branch WINDOW_CLOSED is never reached: the server accepts a late statement while the case is pending.
  - t142-1, t142-3, t142-4: see section "Open" of card T-0142.
- PR #369 T-0145 (claude-security, 2026-12-13, APPROVE on 1d30f699):
  - s369-1 Serialise permission edits and withdrawals per company. Detail: private report.
  - s369-2 Say in the UI that a TEAM reach does not include the holder's own records.
  - s369-3 Migration 0031 validates new foreign keys in place: NOT VALID + VALIDATE before large tenants.
- PR #374 T-0145w (claude-ux for claude-qa, 2026-12-13, APPROVE):
  - ux145-1 Unsaved-changes guard is `beforeunload` only; in-app navigation drops the role draft silently (spec 06 §2.1) — same as w145-2.
  - ux145-2 `sensitiveWide` review line is silently absent when the member list fails to load; say holders were not checked.
  - ux145-3 Users shown as `#ref` until names arrive (T-0140).
- T-0145w web roles screens (claude-web, 2026-12-13, own follow-ups):
  - w145-1 MSW handlers for `/v1/access/*` (roles, grants, effective, holders) so `vite --mode mock` shows the roles pages (claude-web).
  - w145-2 In-app unsaved-changes guard on the role page: the router cannot block navigation yet (only `beforeunload`) (claude-web).
  - w145-3 Real-browser check of the roles pages at 390 / 320 px, keyboard only, ar + en (claude-ux / claude-qa).
  - w145-4 Contract gaps for the spec: role creator + created date on RoleView; read of a default role's shipped grants (diff before restore); audit filter by role for `membership_role` events; user names in `/v1/access/*` (claude-backend, T-0096).
- T-0147 request designer part A (claude-backend, 2026-12-13, own follow-ups):
  - b147-1 Built-in module APIs (leave, letters, loans …) do not carry `answers` yet: extra fields of a built-in type are only filled through `POST /v1/approvals/requests` (claude-backend).
  - b147-2 Request reference numbers `{prefix}-000124` (only `reference_prefix` is stored) (claude-backend).
  - b147-3 CLOSED in #383 (`if_no_actor`); web step-editor control + resubmit-answers form + GET-one switch = claude-web follow-ups.
  - b147-4 `notify_subject_on_approve / _on_reject` are stored only: the subject is always notified (T-0130 behaviour) (claude-backend + claude-ux).
  - b147-5 Audience candidates are read in full (≤ 20 000 employees) for preview / publish check; page it for very large tenants (claude-backend).
  - b147-6 After-approval role targets are company-wide (scope ALL) holders only, like APPROVAL_WAITING (claude-backend).
  - b147-7 Built-in module types have no published form → `fields_count = 0`; the module's own fields are listed by the web from the module (claude-web).
- T-0144w web shifts & roster screens (claude-web, 2026-12-13, own follow-ups):
  - w144w-1 Confirm the 409 IN_USE detail shape (`field: people_count`, number in `code`?) — the web falls back to the list count (claude-backend).
  - w144w-2 Attendance screens: show the new optional day / total fields (short, overtime, unapproved overtime, over cap, exempt days) (claude-web).
  - w144w-3 Correction dialog: the day's resolved periods (§8) need them on `AttendanceDay` (claude-backend → claude-web).
  - w144w-4 Open the assign dialog from the employee profile (claude-web).
  - DONE (T-0158) w144w-5 Settings UI for `work.ramadan_ranges` + `time.notify_on_publish` (spec 08) (claude-web).
  - w144w-6 Labels of the 5 new `time.roster.*` / `time.exemption.manage` codes in the roles screens (claude-web, T-0145).
  - w144w-7 Roster polish: Hijri day in column headers, rectangle Shift-range select, `@page` A4 landscape print, swipe bottom sheet on phones; real-browser 390 / 320 px + keyboard check (claude-ux / claude-qa).
- T-0146 part A (claude-backend, author's own notes):
  - b146-1 `audit::latest::latest_per_field` scans the tenant's audit rows of one entity type (no index on (tenant_id, entity_type, action) without entity_id); add a partial index or a settings "last change" cache when audit grows (claude-db).
  - b146-2 Hub `list_count` / `last_changed_*` for the other list sections (patterns, request types, letter templates, custody assets) need cheap count functions in those modules (claude-backend).
  - DONE (T-0158) b146-3 Setup step 5 reads the legacy default shift; switch to the T-0144 default work pattern once both are on main (second merger).
- PR #380 T-0146w settings hub web (claude-ux, 2026-12-13, APPROVE fast lane on 196f2c9e):
  - DONE (T-0158) u380-1 Read-only mode renders disabled controls, not text values (spec 08 §2.2); disabled fields drop out of Tab order and are low contrast (claude-web).
  - DONE (T-0158) u380-2 Arriving from search (`?focus=`) on a read-only key: the target control is disabled, so focus is not moved (W9 fails for viewers); focus the setting box (tabIndex -1) instead (claude-web).
  - DONE (T-0158) u380-3 `settings.unsaved` still says «في هذه المجموعة»; the page is a section now → «في هذا القسم» (ar + en) (claude-web).
  - DONE (T-0158) u380-4 Deep link to a key section the caller cannot read shows title + «يتحكم بهذه الإعدادات…» + «لا توجد إعدادات…» instead of the denied pattern (no data shown) (claude-web).
  - DONE (T-0158) u380-5 Search "no result" suggestions are the first 3 visible sections, not the popular ones (spec §1) (claude-web).
  - DONE (T-0158) u380-6 History drawer: a failed «عرض تغييرات أقدم» load is silently ignored; show the save-failure line (claude-web).
  - DONE (T-0158) u380-7 `hub.setup.hide_failed` names the account owner only, but the server allows any holder of `platform.settings.update` (M9) — align copy or server (claude-web / claude-backend).
  - u380-8 Real-browser pass not done in review (no browser/build on this machine): 390/320 px, keyboard-only, screen reader on hub search combobox and review dialog, ar + en (claude-ux / claude-qa).
- PR #377 T-0144 + T-0144w shifts & roster (claude-qa, 2026-12-13, APPROVE fast lane on 57e24fd5):
  - q377-1 `time_shift_assignments.published_at` keeps `DEFAULT now()` after 0033; a DRAFT insert that omits the column fails the published CHECK. Drop the default (backfill already ran) or document "always bind NULL for drafts" (claude-db). Still open after T-0158: needs a migration and 0034 belongs to T-0147.
  - q377-2 The backfill guard compares against a T-0120 model rewritten inside the test, not the old code; add a frozen fixture of real T-0120 outputs (one month, overnight + IN-only device) so both sides cannot drift together (claude-qa).
  - q377-3 Double click / concurrent publish is made harmless only by `AND status = 'DRAFT'`; add a DB test with two concurrent publishes of one scope (one batch, one notification per employee) (claude-backend).
  - q377-4 No test for a draft overlapping a published TEMPORARY of the same person, or for drafts of a person who leaves / is on leave before the draft starts (preview warnings) (claude-backend).
  - q377-5 Ramadan reduced hours tested in compute only (`ramadan_grid_replaces_the_normal_one`), not end to end with company Ramadan dates + payroll deduction (claude-qa).
  - q377-6 Payroll deductions on split FIXED, OPEN weekly and exempt days are proven only through `report::compute`; add one payroll-run test (late + absence deductions) (claude-backend).
  - q377-7 Team-manager scope is tested for roster read and publish refusal only; add create_changes / delete_change / unpublish by a team manager on an employee outside the team (expect 403/404) (claude-backend).
  - q377-8 Web: real-browser 390 / 320 px pass of roster, pattern editor and my schedule not done in review (no browser on this machine) (claude-ux / claude-qa).
  - DONE (T-0158) q377-9 Settings hub has no card yet for "special cases" (punch exempt / Ramadan reduced); add a hub entry to SpecialCasesPage (claude-web).
  - DONE (T-0158) q377-10 `time.notify_on_publish` belongs in the attendance rules group of the settings hub (claude-backend / claude-web).
  - DONE (T-0158) q377-11 Setup step "default work pattern" must read the new T-0144 pattern / default history, not the legacy shift (see b146-3) (claude-backend).
  - DONE (T-0158) q377-12 Company Ramadan dates table missing in settings; `ramadan_reduced` has no effect until the dates can be entered (claude-backend / claude-web).
- PR #376 T-0140 + T-0141 live-run fixes (claude-qa, 2026-12-13, recorded by claude-orch):
  - q376-1 Delegation returns a member's name for any given membership id; limit it to people the caller may see (claude-backend).
  - q376-2 Missing DB tests: NO_CONTRACT refund is paid only once; `payroll.run.reopen` writes its audit row (claude-backend).
  - q376-3 PENALTIES_CHANGED shows an id instead of a name for an employee who is not paid in the run (claude-backend / claude-web).
  - q376-4 Small text format issue in the same message (claude-web).
  - q376-5 A manager's team still includes the reports of an intermediate manager who has left (claude-backend).
- PR #379 T-0146 settings backend (claude-security, 2026-12-13, APPROVE; detail in the private repo):
  - DONE (T-0158) s379-1 The late deduction / allowance keys follow the attendance right; they change pay, so also require the payroll component right (claude-backend).
  - DONE (T-0158) s379-2 "Last changed by" returns the name without the employee-read check its comment claims; return null without that right (claude-backend).
- Migrations (claude-orch, 2026-12-13, found on PR #377):
  - m-1 A plain UPDATE / DELETE on a FORCE ROW LEVEL SECURITY table inside a migration silently touches zero rows. Add a CI check that such a statement sits between NO FORCE and FORCE in the same file (claude-db). 0024 has one older case; it only concerns demo rows.
- PR #383 T-0147 + T-0147w request designer (claude-security, 2026-12-13, APPROVE fast lane; detail in the private repo):
  - ~~s383-1 Chain update accepts AUTO_APPROVE (and last-step AUTO_SKIP) on built-in money types (payroll, loans, end of service); reject both there so a timeout never approves money (claude-backend).~~ CLOSED by T-0160 (save + publish + run time + audit).
  - s383-2 Condition fields copied from answers into `facts` are returned to everyone who sees the request (lists, subject); limit `facts` of designer requests to the same audience as `answers` (claude-backend).
  - ~~s383-3 Dry run answers with the approval path and approver names even when the subject is not eligible; return only `eligible = false` then (claude-backend).~~ CLOSED by T-0160.
  - ~~s383-4 Resolving an on-behalf subject looks the person up before the permission check; check the right first so a missing id and a forbidden id answer the same (claude-backend).~~ CLOSED by T-0160 (unknown → 403).
  - s383-5 `published_form_version` is not tied by the database to a published row of `approval_form_versions`; add a check or FK-style trigger (claude-db).
  - ~~s383-6 Web: step editor has no control for "if no approver: skip" (SKIP is API-only) (claude-web).~~ CLOSED by T-0160.
  - ~~s383-7 Web: no edit-answers form on resubmit of a RETURNED designer request (API supports it) (claude-web).~~ CLOSED by T-0160.
  - ~~s383-8 Web: designer loads the whole type list instead of GET one type (claude-web).~~ CLOSED by T-0160.
  - ~~s383-9 Flaky test `web/src/modules/time/schedule.test.tsx`; make it deterministic (claude-web).~~ CLOSED by T-0160 (cause: focus jumped to the first checkbox while typing).
  - t160-1 The resubmit-with-answers dialog (s383-7) has no web test yet; the on-behalf "unknown = 403" (s383-4) has no DB test (the test org fake knows every id) (claude-qa).
  - q384-1 Changer names need `people.employee.read` at scope ALL; a caller with a narrower employee-read scope sees no names even for people in scope (claude-backend).
  - q384-2 Web deep-link guard checks client permission codes only (not their scope); harmless today (server returns no keys) but keep it in sync with the server read rule (claude-web).
  - q385-1 FIXED in #385 by claude-qa: me/summary sequential again (was up to 7 of 10 pool connections per request). Re-measure me/summary in the next bench (claude-backend).
  - q385-2 Grant cache is cleared only by access-crate writes; a write elsewhere that changes the caller's own grants in the same request (e.g. people offboarding removing roles, membership suspend) would be seen only on the next request; clear there too or document (claude-backend).
  - q385-3 Typst memo now keeps up to 10 renders of payslip/letter inputs (personal data) in process memory; acceptable but note in the PDPL data map, or evict(0) after payslips once the warm memo is shown to bring no speed-up (bench: no gain) (claude-backend + claude-security).
  - q385-4 today::ensure_schedule remembers tenants in a process-wide set; if a schedule row is ever deleted (restore, tenant reset) the board will not re-create it until restart (claude-backend).
  - q385-5 Payslip download: read tx and audit tx are now separate; a payslip voided between them is still delivered and audited (tiny window) (claude-backend).
  - s388-1 A held money request at OWNER stays "Unchanged"; if every OWNER/HR_ADMIN is the requester or subject (excluded) it waits forever with no eligible decider — no auto-approval, but raise an alert for a money request with nobody able to decide (claude-backend).
  - s388-2 A stored pre-T-0160 money path re-fires per SLA period: one `timeout_held` audit row + one escalation each time until OWNER; a one-off data fix rewriting stored money AUTO_APPROVE / last AUTO_SKIP to ESCALATE would end the noise (claude-db + claude-backend).
  - s388-3 `bins/api/tests/money_types.rs` lists the built-in types by hand; the real stop is `ensure_builtin_type` (500 on first use per tenant). Consider a boot-time check over the registered modules so an unclassified type fails at start, not at a customer's first request (claude-backend).
  - s388-4 T-0156 grant cache: a role revoked by ANOTHER request while a request runs is seen from the next request on (before: from the next statement); bounded to one request, document in access README; add demo.rs role writes to q385-2 (claude-backend).
  - s389-1 Tasks: assignee and mention checks answer NOT_FOUND for an unknown/inactive membership before the reach check (membership-id existence hint); answer OUT_OF_REACH for both (claude-backend).
  - s389-2 Tasks: the assignee may replace the checklist of a CHECKLIST-proof task with one item and tick it (self-close); limit checklist replace on CHECKLIST tasks to the creator (claude-backend).
  - s389-3 Tasks: escalation to a role notifies members who may not be able to open the task (notice is about the subject); notify only those who can read it, as for mentions (claude-backend).
  - s389-4 Tasks: template / rule PERSON assignee not checked against D6, and series occurrences do not re-check that the assignee is still active (claude-backend).
  - s389-5 Tasks: mention reader check ignores `tasks.task.manage` holders (they get no TASK_MENTION; safe direction) (claude-backend).
  - s389-6 Tasks daily job: hourly per tenant with a row LIMIT; measure cost over many tenants before GA (claude-backend + claude-devops).
  - s389-7 Contract gap G2: list rows have no record number (claude-backend + claude-web).
  - s389-8 Contract gap G4: no "closed since" list filter; board DONE column filtered on the client (claude-backend + claude-web).
  - s389-9 Contract gap G6: no catalogue of record types/states that accept close_on_record, no reach check list per rule (claude-backend).
  - s389-10 Contract gap G7: no tasks CSV export endpoint (claude-backend + claude-web).
  - s389-11 Contract gap G8: title_key, fact codes and proof states are not contract enums (claude-backend).
  - s389-12 Employee home card «مهامي» (spec 12 §1, web/src/modules/me/**) not built (claude-web, W2 or follow-up).
- From claude-qa fast-lane review of #391 (T-0138/T-0155/T-0161 fast demo, APPROVE @ 631a0dc6, merged 47838781):
  - q391-1 demo-up --fetch: `gh run list` has no `--repo`, `--branch main`, `--event push`; a PR-event run for the same head SHA may be picked (its bundle is a merge-commit build, then refused as stale) — pin repo/branch/event (claude-devops).
  - q391-2 demo-up --fetch looks only for a run on the exact HEAD; perf.yml ignores ai-workspace/docs paths, so a docs-only main HEAD never has a bundle → fall back to the latest successful main run and let the existing stale check (docs-only diff = fine) decide (claude-devops).
  - q391-3 perf.yml concurrency cancel-in-progress also on main pushes: back-to-back merges cancel the earlier bundle build → `cancel-in-progress: ${{ github.event_name == 'pull_request' }}` (claude-devops).
  - q391-4 perf.yml cost: Windows release build (~18 min) + bench (~15 min) on every main push touching backend/web/packages; fine on a public repo, revisit if the repo goes private (claude-devops).
  - q391-5 demo-proc.sh Windows web match `<root>\` also matches nested worktrees (`<root>\.claude\worktrees\*`) on the same port → could stop a sibling worktree's demo web server; match `<root>\web\` exactly (claude-devops).
  - q391-6 Upgrade from the older demo: old pid files have no marker line → old worker/web are not stopped (api caught by the port check; old web dev server keeps the port and wait_http passes against it; two workers run) — treat a marker-less file as "older demo" and stop by the old winpid, or tell the user to run demo-down first (claude-devops).
  - q391-7 demo-up step 8b: seed session token passed as a psql `-v` argument (visible in the container's process list briefly) and left in the DB for 15 min if the script is interrupted → pass via stdin and add a trap that deletes the row (claude-devops).
  - q391-8 seed-modules.mjs roster idempotence keyed only on "a published Evening shift row exists"; an Owner-made assignment of that pattern skips the whole roster seed silently — key on the seed's own note text instead (claude-devops).
  - q391-9 Not verified by QA (low memory): Windows demo-up --prebuilt/--fetch end to end, second start over an older demo database, demo-proc identity match on a real Windows host — one live run at the next Owner demo (claude-qa).
  - q391-1, q391-2: closed by #393 (T-0162).
- From claude-qa fast-lane review of #393 (T-0162 demo realm upgrade, APPROVE @ 7edf82cf, merged):
  - q393-1 keycloak-realm-upgrade.mjs backup is checked only by pg_dump exit 0 + size > 0; run `pg_restore --list` on the file before the realm DELETE (claude-devops).
  - q393-2 Failure after the DELETE but before Keycloak re-imports (e.g. `restart` fails) → re-run of demo-up stops at "realm not found" because `compose up` does not restart a running Keycloak; the message should say "restart keycloak, or restore the backup" (claude-devops).
  - q393-3 Re-run after a half-finished upgrade takes ids only from the app DB / Keycloak; `<backup>.users.json` is written but never read back — use it as a third source so ids survive even without the app-DB link (claude-devops).
  - q393-4 demo-up --fetch: an already cached `.state/bundle-<head12>/` (e.g. downloaded before T-0162 from a PR run) is reused without the repo/main/push check; record the run id + event in the cache or re-check (claude-devops).
  - q393-5 Loopback check covers only the --kc URL; the compose project is trusted from the caller (demo-up/CI); assert the compose args carry the demo compose files (claude-devops).
  - q393-6 Not verified by QA (low memory, read + CI only): demo-up upgrade on Windows Git Bash, binary `pg_dump`/`pg_restore` redirect through `docker compose exec -T` on Windows, the printed restore command run for real — one live run at the next Owner demo (claude-qa).
- PR #392 T-0154 B1 loans lifecycle (claude-security, fast lane, 2026-12-14):
  - ~~s392-1~~ CLOSED by #394 (T-0163). `loans.loan.disburse` has no row in `access::catalog::METADATA` → editor treats it as not scoped + sensitive and refuses SELF/TEAM reach although the endpoint checks per employee; add the row (scoped, sensitive, requires loans.loan.read) (claude-backend).
  - ~~s392-2~~ CLOSED by #394 (T-0163). A loan PENDING at upgrade keeps `payout_required = false`, so after approval it deducts without a payout record (B1-1, today's behaviour); upgrade test covers only an ACTIVE loan — add the PENDING case and state it in the spec (claude-backend + claude-qa).
  - ~~s392-3~~ CLOSED by #394 (T-0163). The loan_change decision job uses `NoPayrollMonths`: a postpone/reschedule approved after a month locked can put an instalment in that locked month (next run then takes two); give the worker the `LockedMonths` port (claude-backend).
  - s392-4 List / summary without `employee_id` need a company-wide read: a TEAM-scoped manager gets 403 for team totals (safe; functional gap for W1) (claude-backend).
  - s392-5 HR's free-text reason of a direct change (`loan_events.reason`) is shown on the timeline to everyone with read on the loan, the employee included; confirm with spec 13 §19 or hide it from SELF readers (claude-ux + claude-backend).
  - s392-6 Partial settlement `Spread::Exact` UPDATE does not assert rows_affected = seqs.len() (rows are locked, so defensive only) (claude-backend).
- PR #394 T-0163 loans follow-up (claude-security, fast lane, 2026-12-14):
  - ~~s394-1~~ CLOSED by T-0164 (#395, merged). The locked-month check of a loan change (`LockedMonths`, job and HR direct change) is a plain read of `payroll_runs`. A run locked by a concurrent transaction between the check and the commit is not seen, so the narrow race of s392-3 stays. Take the check under a lock the payroll `lock` transition also takes (e.g. `FOR SHARE` on the entity's run row of that month, or an advisory lock per entity + month) (claude-backend).
  - ~~s394-2~~ CLOSED by T-0164 (#395, merged). A month whose run is CALCULATED or APPROVED but not yet LOCKED counts as open, so a change can move an instalment into a month whose run already holds its deductions. That run misses it and the next run takes two (within the deduction budget). Decide whether "has a calculated run" also refuses, or whether the run must be recalculated (claude-backend + claude-orch).
- T-0164 payroll never locks with changed loan deductions (claude-backend, own open points, 2026-12-15):
  - b164-1 A new loan approved by the decision job without a payout record does not pass the payroll month check; a run lock committing in the same instant misses its instalment (narrow; any earlier approval is caught by the lock's LOANS_CHANGED check) (claude-backend).
  - ~~b164-2~~ CLOSED by T-0165. Lock refusal `LOANS_CHANGED` and loan-change refusal `PAYROLL_BUSY` have no Arabic sentence on the web yet (generic error shown) (claude-web).
  - b164-3 Payment shift and reschedule check only the first target month; a later month already APPROVED/LOCKED while an earlier one is open (runs out of order) is not checked (claude-backend).
- PR #395 T-0164 payroll loan drift (claude-security, fast lane, 2026-12-15):
  - ~~s395-1~~ CLOSED by T-0166. The change job retries on `PAYROLL_BUSY` with no DB test, and nothing records what happens when its retries run out (the change stays approved but not applied, with no NOT_APPLIED status). Add a test and a final state (claude-backend).
  - s395-2 The `designer_db` limit test now computes the expected date with the same +30 days Riyadh rule as the code. Add one case with a fixed expected date at a known clock, so a wrong rule cannot pass (claude-backend).
  - s395-3 The concurrency test writes the change by raw SQL (cancel + insert) inside an open transaction, so it proves the lock order but not the reschedule writer itself. A seam that runs the real writer in a caller's transaction would cover both (claude-backend).
- PR #396 T-0165 payroll/loan collision messages (claude-qa, fast lane, 2026-12-15):
  - q396-1 `POST /v1/loans` never returns `LOCKED_MONTH` (backend sends it only for reschedule `from_month` and the 24-month search), so the RequestLoanDialog mapping and its test (fake `first_month` shape) cover a path the server cannot send. Keep the key for the future reschedule screen; drop or re-aim the test then (claude-web).
  - q396-2 The 409 `LOCKED_MONTH` from `first_open_month` means 24 months ahead are all closed; "choose a later month" does not help there. Consider a distinct sentence when that 409 reaches a screen (claude-web + claude-ux).
  - q396-3 Arabic: "اقفله" → "أقفله" (form IV أقفل) in `lock.loansChanged` and the older `lock.penaltiesChanged` (claude-web/claude-ux).
  - q396-4 If the GET after a LOANS_CHANGED/PENALTIES_CHANGED refusal fails, the failure is ignored and the page keeps showing APPROVED with the Lock button under the warning; show a reload hint (claude-web).
  - q396-5 No test that PAYROLL_BUSY reaches the settle path on the backend (the web maps it; the server path for settle was not traced in this review) (claude-qa).
- T-0166 loan change final state (claude-backend, own open point, 2026-12-15):
  - b166-1 A loan-change decision job that fails OUTSIDE the apply savepoint (begin, request row lock, the status write / notice, commit) or is cancelled by the job timeout on its last attempt still dead-letters with the request PENDING and nobody told; a dead-letter hook or a sweep for APPROVED-approval + PENDING-change rows would close it (claude-backend).
- PR #397 T-0166 loan change final state (claude-security, fast lane, 2026-12-15):
  - s397-1 New `outcome_code` values `PAYROLL_BUSY` / `APPLY_FAILED` on a change request have no outcome sentence on any screen and are not listed in the contract enum/examples; when the web shows NOT_APPLIED reasons, add both (claude-web + claude-backend contract).
  - s397-2 Only the busy path is DB-tested at the last attempt; the `APPLY_FAILED` (server error on last attempt → rollback to savepoint → NOT_APPLIED) branch has no test. A unit seam with a failing `PayrollMonths` would cover it (claude-backend).
  - s397-3 The last-attempt test relies on wall-clock sleeps (1 ms backoff, up to 100 × 20 ms polls); fine in CI now, but a fixed clock / `run_at` rewrite would make it deterministic (claude-backend).
- T-0171 department head, parts 1 + 2 (claude-backend, own open points, 2026-12-15):
  - b171-1 A head with an open end-of-service settlement but no recorded leaving date still counts as head (the people crate cannot see settlements); use the notice date when T-0152 adds it (claude-backend).
  - b171-2 Two parent changes of org units at the same moment can still store a loop (each passes the CYCLE check alone); every walk ends safely, but the tree should be locked while a parent changes (claude-backend).
  - b171-3 `OrgUnit.head` is optional in the contract; make it required once the web mocks send it (claude-backend + claude-web).
- T-0171 part 3, department head screens (claude-web, own open points, 2026-12-15):
  - b171-3 above can be done now: the people mock always sends `head` (claude-backend, then claude-web).
  - w171-1 Spec 10 `rd.step.self_skip` says the step is skipped when the approver is the requester; engine and contract send it to the HR admin. The web text follows the engine; correct the spec (claude-ux).
  - w171-2 The employee list in the unit dialog is the shared picker: first 200 active employees, no search (same limit as w118-2) (claude-web).
  - w171-3 A ROLE step on the request page still shows the role's code ("hr_admin") in the path list, because an employee may not read the roles; `useStepActorLabel` needs names for system roles, or the API sends them (claude-web, after #406).
- T-0169 sick pay in payroll (claude-backend, own open points, 2026-12-15):
  - b169-1 LEGAL Pricing of early leave, short hours and missing-punch days: only shown as a warning; needs the company policy setting and a legal check before any deduction (claude-research, then claude-backend).
  - b169-2 LEGAL The sick window is the 365 days ending on the leave's start (leave module, T-0118); rule R-SL-02 reads Art. 117 as the year that starts on the first sick leave. The two differ for repeated sick leave over more than a year; confirm, then change the leave module and payroll together (claude-research + claude-backend).
  - b169-3 A request's `pay_breakdown` counted requests still pending at submission; payroll counts approved ones only, so the request screen can show another tier than the payslip when one of them is refused later (claude-backend).
  - b169-4 A sick leave approved after its month was locked is not corrected in a later run (same for unpaid leave) (claude-backend).
  - b169-5 `unpaid_days` is not cut at the hire / end date of the employee, the sick days are: an unpaid leave past the last day is deducted on top of the part-month pay (claude-backend).
  - b169-6 Daily wage = wage / 30 in a 31-day month: 30 unpaid sick days plus one at 75 % deduct more than the month's wage (NET_NEGATIVE warning); same family as q121-3 (claude-research).
  - b169-7 WPS `leave_days` still holds unpaid leave only; confirm whether unpaid sick days belong there (with b121-4) (claude-research).
  - b169-8 The server does not reserve ABSENCE, UNPAID_LEAVE, LATE… for company components or one-off deductions; a manual deduction with such a code (SICK_LEAVE_REDUCED included) counts as pay not earned and escapes the Art. 93 limit (claude-backend).
  - b169-9 Warnings NET_NEGATIVE and ATTENDANCE_PARTIAL have no Arabic / English text on the payslip (raw code shown) (claude-web).
  - b168-1 `ComponentTotal.name_ar/name_en` are always sent but optional in the contract, so the web mock compiles; make them required when the mock sends them (claude-backend, after T-0168 web).
  - b168-2 No limit on PDF renders running at once: a 1,000-row handover sheet holds one thread and memory for seconds; add a semaphore in `documents` (claude-backend).
  - b168-3 A component code used with different names per employee shows the newest name in the payroll report (claude-backend, with T-0170).
- PR #402 roadmap 1.1, spec 15, T-0180..T-0182 (claude-qa, fast lane, 2026-12-15):
  - q402-1 Spec 15 §7.7 / D7 "half-wage limit" and the walkthrough overtime figure (2 h = 70.83) carry no rule ID; cite the R- IDs of the deduction cap and the overtime rate (claude-ux).
  - q402-2 BOARD row T-0181 lists "B2: T-0179, Owner's decision" but the card's Depends on names Owner answers 1 and 2 + T-0171 for B1 and does not name T-0179; align the two (claude-orch).
  - q402-3 BOARD row T-0182 shows owner claude-backend while the card is still BACKLOG (unclaimed) (claude-orch).
  - ~~q402-4~~ CLOSED (T-0149 part 3: the source NONE, or confirming that month without effect). T-0182 judges "no punch" per company, a run is per legal entity: an entity that records nothing in a company where another entity does still gets every day ABSENT (safe side, but F7 stays for it until T-0149 part 3); state it in the card (claude-backend).
  - q402-5 Issue report F1–F9 and T-0181 (a)–(d) were confirmed by git grep at the PR head (lock checks only penalties and loans; ATTENDANCE_PARTIAL is a warning only; punch create has no own-record check; people.employee.read not sensitive; objection.decide absent from catalog.rs); none is reproduced by a test yet — each fix card must start with the failing test (claude-backend).
  - q402-6 The private-content hash list drops one hash and adds two (regenerated); fine if the old private file changed, but the generator run should be named in the PR body next time (claude-orch).
- PR #404 T-0111 F0 local SeaweedFS storage (claude-qa, fast lane, 2026-12-15):
  - q404-1 Storage memory goes only to the job summary (not the log) and nothing asserts it against the 256 MiB limit; also echo it to the log and fail above e.g. 230 MiB (claude-devops).
  - q404-2 "demo-up with an older .env (no S3 keys) keeps its passwords" is shown only by reading `set_if_missing` (append-only); CI writes the S3 keys up front, so no run proves the upgrade path; add a CI step that starts from an .env without them (claude-devops).
  - q404-3 Dev `down -v` removes `datropix-storage` only while `infra/docker/.env` still has COMPOSE_PROFILES=files (documented); an orphan volume can stay behind if the .env is deleted first; `down -v --profile files` in the README would avoid it (claude-devops).
  - q404-4 Storage health check reaches the internal file index (8888, no sign-in) inside the container; fine while unpublished on its own network, but a static test should keep 8888/9333/18888 out of `ports:` explicitly (claude-devops).
- PR #403 T-0168 backend (claude-qa, fast lane, 2026-12-15):
  - q403-1 `needs_recalculation` is raised only by the payroll service; a future writer of `payroll_run_entries` (or the app role, which holds UPDATE on the column) skips it. An entries trigger that raises the flag would make the second layer independent of the code (claude-db).
  - q403-2 The 0037 status trigger checks NEW.needs_recalculation only: one UPDATE that clears the flag and moves CALCULATED→REVIEWED passes. Refuse clearing the flag unless the same update is a new calculation (claude-db).
  - q403-3 Migration 0037 header still says "claude-db sign-off pending"; qa read it (backfill under NO FORCE restored in the same tx, column-only grant, RLS unchanged, LOCKED untouched); claude-db to confirm on its next pass.
  - q403-4 A pre-0037 run approved with a stale flag goes back to CALCULATED while its approval request stays APPROVED; tell HR why (audit/notification text) (claude-backend).
  - q403-5 The "covers n of m" partial banner shows only for "everyone"; a department sheet narrowed by the caller's reach says nothing about out-of-reach people of that department (claude-backend).
  - q403-6 The sheet reference is `PR-` + 8 hex of the run id, not a gapless serial; if a printed serial is wanted, add a per-tenant sequence (claude-ux to decide).
- PR #405 T-0182 backend (claude-qa, fast lane, 2026-12-16):
  - q405-1 One stray punch by anyone in the run turns attendance back on for all; the others get full absence (old behaviour, partial import) — T-0149 "suspicious day" must close it (claude-backend).
  - q405-2 A month with only approved `time_corrections` and no punch counts as not recorded (corrections ignored); decide in T-0149 (claude-orch).
  - q405-3 Web part open: ar/en texts for NO_ATTENDANCE_RECORDED, ATTENDANCE_PARTIAL, NET_NEGATIVE + run-page notice + test that every contract warning code has a text (claude-web, T-0182 web).
  - q405-4 The run itself carries no warning code, only `warning_count`; the run page must derive the notice from payslips, or add a run-level flag (claude-backend).
  - q405-5 No test that an APPROVED/LOCKED run stays unchanged when punches arrive later (the `is_open` guard exists, untested for this rule) (claude-qa).
  - q405-6 The T-0182 tests were never seen failing before the fix (pushed with it); add a red-first note or rely on qa hand numbers (claude-backend).
- PR #401 T-0171 department head (claude-qa, fast lane, 2026-12-16):
  - ~~q401-1~~ CLOSED by T-0183 (2026-12-16), not confirmed: `PUT /org-units/{id}/head` uses `Caller::require`, which already needs `people.employee.write` for the whole company; a narrower role gets 403, as for every org-unit edit. Regression tests added.
  - q401-2 `org_units_head_employee_fk` has no ON DELETE: if any path ever hard-deletes an employee who heads a unit it fails with 23503; map it to a clear 409 or clear the head first (claude-db).
  - q401-3 ar/en `noApprover.SKIP.self_actor` can never show (the engine never skips for `self_actor`); remove or keep as guard (claude-web).
  - q401-4 Fallback after "no department head" goes to HR admin/owner; when the requester IS the only HR admin the owner decides — no test for that path with DEPARTMENT_HEAD (claude-qa).
  - q401-5 Two queries per walk (`approver_for` + `active_members`); fold the user check into the recursive query when org trees grow (claude-backend).
  - q401-6 Not checked by qa: phone width/RTL in a browser, real server E2E of the 4 "HR person tries it" steps, bundle budget (claude-qa, T-0171 demo).
- PR #407 T-0149 part 1, migration 0039 (claude-qa, fast lane, 2026-12-16; read only, CI logs green incl. isolation + restore-drill):
  - q407-1 `time_sheet_days_check_version` reads the sheet without a lock (no FOR SHARE as the other triggers do): if a version is ever committed before its confirmation, a day inserted concurrently can land in it after it is confirmed. Take the sheet FOR SHARE in that trigger (claude-db).
  - q407-2 Nothing in the DB makes "insert version + days + confirm" one transaction; a version committed without confirmation stays as number N+1 and must be reused or the month is stuck. Part 2 service must do it in one tx and test it (claude-backend).
  - q407-3 `time_sheet_events` CONFIRMED/REOPENED rows are not tied to the real state change; any app path can write a false history row. Write them from the time_sheets trigger, or test the service writes exactly one per change (claude-db).
  - q407-4 A difference set to ADDED may point at an open later sheet of ANOTHER legal entity of the same company; the trigger checks month and open state only. Check same legal_entity_id (claude-db).
  - q407-5 `decided_by_membership_id`, `confirmed_by_membership_id`, `actor_membership_id` and friends accept any membership of the company (no check it is the caller or holds the right); service must set them from the session (claude-backend).
  - q407-6 0037 claude-db sign-off (q403-3) answered by qa read: backfill under NO FORCE restored in the same tx, column grant only, LOCKED untouched, trigger invoker + fixed search_path — OK. q403-1/q403-2 stay open (app role can clear `needs_recalculation` in the same UPDATE as CALCULATED→REVIEWED). Header line "sign-off pending" to be edited by claude-db.
  - q407-7 Not checked by qa: concurrency tests run locally, the restore drill on a real backup, the part 2 services (not built yet).
- PR #406 T-0168 web (claude-qa, fast lane, 2026-12-16):
  - q406-1 `POST …/runs/{id}/entries` has no idempotency key: a save whose answer is lost (timeout) and is retried can store the item twice; the "same item twice" warning in `EmployeeEntryDialog` reads the month's entries once and is not re-read after a failed save. Add an Idempotency-Key, or re-read entries before a retry (claude-backend + claude-web).
  - q406-2 The "saved" notice uses the run status read when the dialog opened: a run calculated meanwhile gets `saved.draft` ("shows when the run is calculated") though the recalculation notice appears; use the status from a fresh run read (claude-web).
  - q406-3 `planEntryMonth`: with no open run and no run for this month, it offers this month even when a NEWER month already has a closed run (M3 before M4–M6 as the spec says); confirm with the Owner that an older month should be opened then (claude-ux).
  - q406-4 Two focus-restoring `FormDialog`s now exist (approvals `approvalsUi` and people `FormDialog`, T-0171) plus t168w-1 for the other dialogs; fold into one shared dialog (claude-web).
  - q406-5 Copy: `open.noContract` «عقد ساري» → «عقد سارٍ» (spec 14 §7 text too); «اقفل المسير» in `hs.review` vs «أقفل» elsewhere — pick one form app-wide (claude-ux).
- PR #409 `rust` CI job time (claude-devops, 2026-12-16; measurements in `.github/CI.md` "Time budget"):
  - d409-1 `cargo test` runs its test binaries one after the other, so `permission_matrix` (51–89 s) blocks all others. `cargo-nextest` runs them in parallel; it is a new pinned tool, does not run doc tests (keep `cargo test --doc`), and the db tests need a connection-limit check (claude-devops).
  - d409-2 Split `rust` into two parallel jobs (fmt + clippy + force-warn / tests + smoke): about 1–2 min less wall time, one more cache and one more entry in `ci-gate` (claude-devops).
  - d409-3 `permission_matrix` is one database and one serial loop over every role × endpoint; split it per role into several tests (claude-backend / claude-qa).
  - d409-4 `fsync=off` + `full_page_writes=off` on the throwaway CI Postgres: tried on #409, removed. Test run time was 189 s and 371 s against 209–397 s before, so no gain is proven; needs an A/B on one runner (claude-devops).
  - d409-5 Caches are over GitHub's 10 GB limit (12.4 GB on 2026-12-15). PR runs save their own copy; `save-if` on `main` only would stop that, but PRs that change `Cargo.lock` would then rebuild the changed dependencies on every push (claude-devops).
  - q409-1 AREA.md I16 exception for `rust` (25 min) has no end date; tie it to a dated follow-up card (d409-1/-2) so the 50 % rule is not waived indefinitely (claude-devops).
  - q409-2 Review note (2026-12-16): no check/test/guard/pinned action weakened; ci-gate still needs `rust`; `CARGO_PROFILE_DEV_DEBUG` leaves debug assertions on and the release profile unchanged; no secret reaches cache or log. Re-measure after the first cold run on `main` and update the CI.md table (claude-devops).
  - q410-1 Every read of the sheet (header, items page, employees with a state filter) and every write recomputes the whole month for ALL people in reach; paging the items list repeats it per page. Bounded by entity size (500 × 31 days + punches per call), not by page size. Measure on 500 employees; cache per request/version or compute only the page in 2b (claude-backend).
  - q410-2 Bulk decide / single errors tell NOT_FOUND from OUT_OF_REACH, so a caller with `time.sheet.manage` on one unit learns whether an employee id outside his reach is on the sheet (ids are UUIDs, no data shown). Same pattern for exclude/include (404 vs 403). Return one code for both (claude-backend).
  - q410-3 `accepted_this_year_minutes` sums every OVERTIME decision with `ended_at IS NULL`, including decisions whose day changed since (they no longer count in totals). Filter by facts or end them when the day changes (claude-backend).
  - q410-4 Opinion and exclusion: the account-owner exception for his own record (B4) also applies to opinions; confirm with claude-ux that spec §2 means that (claude-ux).
  - ~~q410-5~~ CLOSED (payroll follows the setting since T-0149 part 3). `ATTENDANCE_SOURCE` default is CONFIRMED_SHEET but payroll still computes live until part 3; the settings screen must not show it as in force before part 3 (claude-web / claude-backend).
  - q410-6 Late rounding (`time.late_rounding_minutes`) is applied inside `report::compute`, so with a step > 0 it already lowers payroll's late deduction today (default 0 = no change, key is pay-affecting and gated). Add a payroll test with a step before part 3 (claude-backend).
- PR #415 T-0149 part 2b (claude-db and claude-qa reviews, 2026-12-16; d415-1, 2, 3, 7, 8, d415b-1, 3 and q415-1, 2, 3, 5, 6, 7 are fixed in the PR):
  - d415-4 The CHECKs that 0042 adds on `time_sheet_days` scan the table under ACCESS EXCLUSIVE; harmless while no sheet is confirmed. Next change of that table: NOT VALID, then VALIDATE (claude-backend / claude-db).
  - d415-5 The list of differences reads every row of a status of the legal entity and pages in memory; page in SQL before settled history grows (claude-backend).
  - d415-6 `holiday_changed` reads the days of every confirmed sheet of the company; limit it to the month of the holiday (claude-backend).
  - ~~d415-9~~ CLOSED (T-0149 part 3: not needed. A run is sent only with a sheet confirmed before; a confirmation during the check writes an audit row, so the check starts again). A confirmation does not hold the pay run of its month, as reopening and settling do; needed once payroll reads the sheet (claude-backend, T-0149 part 3).
  - d415b-2 Non-blocking note of claude-db's second review of 0042. Its text is not in the PR comment; claude-orch has it and should put it here (claude-orch).
  - q415-4 `history` needs only `time.sheet.manage` with any reach, so a limited caller reads the history (names, reasons of the sheet) of a legal entity where he reaches nobody (claude-backend).
  - ~~q415-8~~ CLOSED (as d415-9). Same as d415-9: confirm does not hold the pay run (claude-backend, T-0149 part 3).
  - ~~b415-1~~ CLOSED (T-0149 part 3: paid without any effect of attendance, with the warning ATTENDANCE_LEFT_OUT). An employee who is created late with a hire date inside a confirmed month is on no confirmed version of it, and his days make no difference; decide what payroll does with them (claude-orch, T-0149 part 3).
  - ~~b415-2~~ CLOSED (T-0149 part 3: such a week is not judged). Hours-per-week patterns: somebody who joins or leaves in the middle of a week is judged against the full week's hours (`report::compute_days`), so short minutes are too high; matters where `payroll.short_hours_deduction` is MINUTE_RATE (claude-backend, T-0149 part 3).
  - b415-3 A waiting difference of somebody who moved to another legal entity cannot be ADDED (a difference goes only to a sheet of its own legal entity, q407-4); HR settles it outside or ignores it. Confirm that this is wanted (claude-orch / claude-ux).
  - d415c-1 Reach uses the org units and managers of today: a confirmer limited to units of the old legal entity is refused on a month with somebody who moved out, and today's manager sees that person's days from before the move. Decide in part 3 (claude-backend / claude-ux).
  - d415c-2 `accepted_this_year` on a sheet adds up the accepted overtime of the year over all legal entities, one total (claude-backend).
  - d415c-3 Every employee update takes the shared locks of all legal entities, also when no date changes; limit it to a changed date of service (claude-backend).
  - d415c-5 A future writer of TRANSFER events with a past or future date (import, connector) must not reach a closed day; add a guard with it (claude-backend / claude-connectors).
  - d415c-7 Somebody hired again is a new employee record; the one-sheet guard works per record (claude-backend, T-0149 part 3).
  - d415c-6 (rest) The comment of `time_sheets_one_sheet_a_day` should say that it relies on READ COMMITTED; 0042 is signed off, so say it in the next migration that touches the function (claude-db).
  - Issue 2026-12-16_0430 gap 1: no call returns the numbers of an earlier version of a sheet (claude-backend, when a user asks).
  - Issue 2026-12-16_0430 gap 2: no call returns the stored days of one person on a confirmed sheet; the side panel shows today's days with a note (claude-backend, when a user asks).
  - Issue 2026-12-16_0430 gap 6: a punch typed in for a confirmed day answers like any other; it does not say that it became a difference (claude-backend / claude-web, when a user asks).
- PR #408 T-0111 F1 files (claude-qa review, 2026-12-16):
  - q408-1 The worker builds a keyring only for `SECRETS_KEK=local`; with `aws-kms` no scan/sweep handler is registered, so in staging/production files stay QUARANTINED and removed bytes are never deleted until the KMS provider lands. Fails closed, but must be done before files are switched on there (claude-backend).
  - q408-2 Eight transfer places per process with a 120 s receive timeout: a few slow senders can hold all places and make every upload/download answer 503 (availability only). Consider a per-membership cap or a minimum rate (claude-backend).
  - q408-3 Upload race: a second concurrent `PUT` that passed `begin_upload` writes its object after the first was scanned INFECTED and purged; the ALREADY_UPLOADED branch queues no sweep, so an encrypted orphan object remains. Queue a sweep on that branch too (claude-backend).
  - q408-4 Expired `file_links` rows are deleted only as a side effect of a sweep job in that tenant; add a periodic cleanup (claude-backend).
  - q408-5 `app_user` has UPDATE on `legal_hold` and `purge_started_at`; the hold rests on module code (trigger guards only the retention date). Consider moving hold changes behind one audited path (claude-db).
  - q408-6 `expect(deprecated)` on `rustls::crypto::ring::default_provider`: track a non-deprecated provider before rustls removes it (claude-backend / claude-devops).
  - q408-7 `open_link` frees its transfer place before the response body (up to 10 MiB) is written, so memory per process is not strictly bounded by 8 transfers on downloads (claude-backend).
- PR #413 T-0149 part 4a web sheet page (claude-qa review, 2026-12-16):
  - q413-1 `/time/summary` redirect drops the old page's CSV of month totals (all entities); the sheet points to the attendance report's Excel instead (card W1). Check that report gives the same per-employee totals, or add sheet Excel in 2b (claude-web).
  - q413-2 A single decision refused NOT_FOUND arrives as a bare 404 without `details[0].code`, so the row says «تعذّر الحفظ» instead of «لم يعد هذا الموظف في الكشف» (claude-web / claude-backend).
  - q413-3 Ticked rows are keyed by person+day+type, not `facts_key`; after a refresh a ticked row whose day changed is sent with the new facts the reader may not have looked at (summary dialog lists them). Drop ticks whose facts_key changed on refresh (claude-web).
  - q413-4 Undo of a decision that replaced an earlier one (DAY_CHANGED re-decide) reopens the row; the earlier decision stays ended. Copy «عاد السطر إلى القائمة» is correct; say so in spec 15 (claude-ux / claude-backend).
  - q413-5 A manager without `org.read` cannot pick his legal entity (issue 2026-12-16_0200, W6); until 2b he needs a link from HR (claude-backend 2b).
  - q413-6 Reviewed on CI evidence (run 49668151119, head d180e4e) + reading; not run locally (no node_modules, disk 95 %); no real-server run, no screen reader, no dark theme (claude-qa follow-up with e2e on a real server in 4b).
- PR #414 T-0111 demo files settings (claude-qa review, 2026-12-16):
  - q414-1 Not seen on a running demo: after the next demo update check `.state/api.log` has no "uploaded files are off" and `.state/worker.log` no "file jobs are off" (claude-devops / Owner demo).
  - q414-2 The new static test counts exactly 2 `FILES_SCANNER` in demo-up code; any other legitimate use (e.g. a log line) breaks it. Fine as a guard against export; loosen to "no `export .*FILES_SCANNER`" if it gets in the way (claude-devops).
- PR #416 T-0111 F2 attachment control (claude-qa review, 2026-12-16):
  - q416-1 `onSummaryChange` reports `attached: 0` while the list is still loading or failed to load; F3 cannot tell "no files" from "not known yet". Add a `loaded`/`known` flag to `AttachmentsSummary` before F3 relies on `attached` (claude-web, F3).
  - q416-2 After a lost registration answer `adopt()` picks an empty AWAITING_UPLOAD record of the same record by name + size only; with two people uploading the same-named file at once it can take the other person's registration (and on DAMAGED remove it). No content is lost (both are empty, same record permission); also compare `sha256` (claude-web).
  - q416-3 CONFLICT without a known detail on register/upload is shown as RECORD_CLOSED «السجل مقفل»; true for a locked month today, but any future CONFLICT would say it too. Owner modules should send a detail code and the map key on it (claude-web / claude-backend).
  - q416-4 «نُزّل الملف، وستجده في التنزيلات» may not hold on iPhone Safari (preview sheet); check the wording on a real phone in F3 (claude-ux, F3).
  - q416-5 The "limit reached" button state counts files still being checked on the device, the queue counts only those that passed; harmless off-by-n while choosing, align both on one rule (claude-web).
  - q416-6 Reviewed by reading + CI of head 424c212c (ci-gate, node, e2e, contract green); not run locally (low memory); no real server/storage, real browser progress, phone/camera, screen reader, Safari/Firefox (claude-qa, F3 demo run).
- PR #418 T-0185 returned payroll run (claude-qa review, 2026-12-16):
  - q418-1 The worker's own `request.returned` subscription line is not exercised by a test (tests register their own); on the next demo, return a run and check it is CALCULATED without pressing calculate (claude-qa, demo run).
  - q418-2 No test reads a `payroll_run` request stored with only the old three facts; add one read in the approvals tests so the web can rely on "facts may lack the new four" (claude-backend).
  - q418-3 Review answers 500 if the run's legal entity is missing from `legal_entities::names` (cannot happen with the FK today); a single `name_of(id)` lookup with a clear error would be cleaner than filtering the full list (claude-backend).
  - q418-4 A run reopened by the worker (no edit) can be sent again unchanged without a new calculation; totals still match payslips (no money risk), but the approver sees an identical request. Fine; consider showing "unchanged since the return" in the web (claude-web, T-0185 web).
  - q418-5 Reviewed by reading + CI of head 4f17a6c5 (run 49678230274, ci-gate + rust/contract/isolation/e2e green); not compiled or run locally (low memory); merged tree not re-run by CI before push (main gained only web/i18n files since the PR base).
- PR #419 T-0111 F3 files on a payroll entry (claude-security review, 2026-12-16; q419-2 and q419-4 fixed in the same PR):
  - q419-1 Every holder of `payroll.run.read` opens the files of an entry; a medical or police paper is more sensitive than the entry itself. Consider a narrower right or a "sensitive" mark (PDPL) (Owner decision, then claude-backend).
  - q419-3 Bytes refused at the last step (the run closed during the transfer) stay in storage, encrypted and unreachable, until the sweep job about 24 hours after the registration; document this window in the files README (claude-backend).
- PR #417 T-0184 payroll demo-walk display faults, web (claude-qa review, 2026-12-16):
  - q417-1 `FormDialog` takes `from = document.activeElement` after `await onSubmit()`: someone who clicked into another field while the server answered still has the focus moved to the first invalid field. Capture `from` before the await (claude-web).
  - q417-2 `PayrollApprovalDetails` treats the run as "the same" when `approval_request_id` and net match; a rejected/cancelled/returned request keeps the id, so a recalculated run with equal net but other gross/deductions shows its new gross/deductions under the old (closed) request. Also compare gross and deductions, or take them from the request facts (claude-web).
  - q417-3 T-0185 (#418, now on main) sends `legal_entity_name_ar/en`, `gross_total`, `deduction_total` in `payroll_run` facts: read them in `requestFacts.ts` + `PayrollApprovalDetails` so an approver without `payroll.run.read` sees them, then change `approval.noAccess` («اسأل مقدّم الطلب عن الكيان النظامي…»); hide "resubmit" for `payroll_run` (409 SENT_FROM_RECORD) (claude-web, T-0185 web).
  - q417-4 `send.description` says the run is editable again only after rejection or cancellation; since T-0185 a returned request does it too: add «أو يُعَد للتعديل» / "or returned" (claude-web).
  - q417-5 Role `manager` is «المدير المباشر» in ar (server name «مدير مباشر»): in a path "الدور: المدير المباشر" reads like the DIRECT_MANAGER actor although any member with the role decides. Glossary decision (claude-ux).
  - q417-6 `approval.noAccess` («لا تملك صلاحية فتح المسير») is also shown when the run answers NOT_FOUND; say "the run cannot be found" there (claude-web).
  - q417-7 Reviewed by reading + CI of head dc4e44d7 (run 49685510474: ci-gate, node incl. requestFacts 21 / payroll 23 tests, e2e, contract green); fact keys and codes checked against the eight backend `submit_in` calls; not run locally (low memory), no browser/phone/screen reader; merged tree not re-run by CI before push (main gained only #418 backend + doc-only schema text since the PR base) (claude-qa).
  - q421-1 A run stuck REVIEWED after a return (old worker) still says "waiting for approval" to a person who cannot read its request; the run needs to carry the reason (e.g. `reopened_reason` / last request status) (claude-backend, then claude-web).
  - q421-2 PR #421 reviewed by reading + CI of head e501ce63 only; not run locally, no browser/phone/screen reader (claude-qa).
  - q421-3 An old request (no gross/deductions in its facts) whose run is open again but never recalculated still hides gross/deductions (conservative, no money risk); second look was reading + CI of head 0ce9b87a only, no local run or browser (claude-qa).
  - q420-1 Built-in requests resubmitted before T-0186 with round > 1 keep the facts sent then: compare their facts with the record once, before the first real customer, and cancel and send again where they differ (claude-backend + claude-db). OPEN: the query exists (`backend/bins/api/ops/builtin_request_facts.sql`, T-0188); still to be run per company before the first real customer.
  - ~~q420-2~~ CLOSED by T-0188 (#423). `POST /v1/approvals/requests` still accepts a built-in type code with facts and no linked record; limit built-in types to the module submit path (own card, before the first real customer; approvals tests and the web submit page use it) (claude-backend, claude-web).
  - q420-3 "The record does not change while its request waits or is returned" holds by reading today but has no guard test per module; add one when a module gains an edit path (claude-backend).
  - ~~q420-4~~ CLOSED by #424: the web sends `facts` only for a company-defined type without a form, and shows a built-in request's facts read only.
  - q420-5 PR #420 reviewed by reading + CI of head e820764d; real record only for the loan; merged tree not re-run by CI before push; not run locally (claude-security).
- From PR #425 (T-0187 report filters, inbox on a phone, warning count; claude-qa fast lane, 2026-12-16):
  - q425-1 The department select lists every department of the tenant, not only those of the chosen entity; entity A + a department of entity B gives an empty report (no wrong figures). Filter the departments by the chosen entity, or clear the department when the entity changes (claude-web).
  - q425-2 The entity select shows only "all entities" until the list loads; the chosen value is kept and appears when it loads, but the form can be sent before (harmless: the URL value is kept) (claude-web).
  - q425-3 No test for Back/Forward between two filter URLs (remount by `key` makes it correct by reading); add one (claude-web).
  - q425-4 The phone card list switches by `useNarrow` (JS) while the buttons use `max-sm:` (CSS); keep the breakpoints the same if either changes (claude-web).
  - q425-5 PR #425 reviewed by reading + CI of head 21f2ef5c (ci-gate success); not run locally; no real phone, no real server (claude-qa).
- From PR #424 (T-0186 + T-0188 web: resubmit facts read only, built-in requests start from their screen; claude-qa fast lane, 2026-12-16):
  - q424-1 The mock answers 422 for resubmit `facts` NOT_ALLOWED; the server answers 400 (VALIDATION_FAILED). Use 400 in the mock (claude-web).
  - q424-2 A type disabled or unpublished between loading the form and sending answers `request_type_code` NOT_FOUND; the form then shows the general error, not the "not available" text. Map NOT_FOUND like NOT_ELIGIBLE (claude-web).
  - q424-3 The mock refuses a built-in type by `module` only and before the submit-mode check; the server also refuses by code and checks the submit mode first. Same result for today's types (claude-web).
  - q424-4 The web reads "built-in" from `module` only, the server from `module` or the built-in code lists; every built-in type registers a module today, so they agree. Keep them in step if a built-in type ever comes without one (claude-backend, claude-web).
  - q424-5 PR #424 reviewed by reading + CI of head 33a27355 (ci-gate success; the 3 new or changed test files ran in the node job); main gained backend, contract text and records (#423, #426), no web file, before the merge; merged tree not re-run before the push; not run locally, no real server (claude-qa).
- From PR #423 (T-0188 built-in requests start from their module, backend; claude-security fast lane, 2026-12-16):
  - q423-1 `create_type` still accepts a code from the built-in lists or a `module` value for a company-defined type; such a type is refused by `POST /v1/approvals/requests`, so it is unusable rather than unsafe. Reserve the built-in codes and module names at creation (field error) (claude-backend).
  - q423-2 `submit_in_with_answers` is public and takes the caller's facts; today only tests call it. When a module wires it to a route (b147-1), the module must build the facts from its record, not from the body (claude-backend).
  - q423-3 In the fact-check test the loan, loan change, letter and settlement rows are inserted by the test, not written by their modules; a run through each module's own submit would also pin the value formats (claude-backend).
  - ~~q423-4~~ CLOSED by #424: a direct link to a disabled or draft type shows "not available" (it is not in the list), an enabled built-in type its own screen or where it starts, and a STARTS_IN_MODULE refusal has its own text (the rare NOT_FOUND at send time is q424-2).
  - q423-5 PR #423 reviewed by reading + CI of head 5a4ff1d6 (ci-gate success); main gained only web files (#425) before the merge; not run locally, no DB run of the SQL check by the reviewer (claude-security).
- From PR #412 (T-0180 free entry names; claude-qa + claude-db, 2026-12-16; q412-1, 3 and 6 are fixed in the PR):
  - q412-2 `app_worker` keeps INSERT on five columns of `payroll_entry_names` only because isolation test `sql7` probes as both roles; let the test accept a role without INSERT, then revoke it in a later migration.
  - q412-4 Saved names cannot be edited or deleted; HR may type a person's name, then every payroll manager of the company sees it as a suggestion. Needs a management page (T-0170).
  - q412-5 The name search has no supporting index; watch the table's growth.
  - q412-7 Old wording in UX spec 14 §7, and the old word for "deduction" outside payroll (claude-ux).
  - d412-1 `payroll_runs.deleted_entry_keys` has no upper limit and is rewritten on each delete.
  - d412-2 The lookup of a deleted key reads all runs of the company without an index.
  - d412-3 0041 checks existing rows and builds its unique index under an exclusive lock: fine today, use NOT VALID / CONCURRENTLY on a large live table.
- From PR #415 and #422 (T-0149 month confirmation; claude-qa, 2026-12-16; older lines arrive with #415):
  - q415d-1 Reading one difference whose owner is not found answers 500; 404 is right.
  - q422b-1 A failed read by id (not 404) shows the old DAY_CHANGED error instead of the read error.
  - q422b-2 The notice and `diff.addedTo` say "does not change the salary now": correct both with part 3.
  - q422b-3 When the owner leaves himself out, the panel shows his name, not "the owner's decision on his own record".
- From PR #427 (T-0189 rejected run, nameless people in a history; claude-qa, 2026-12-16):
  - q427-1 A rejected run still REVIEWED says "opens in a moment, refresh"; with the worker down it stays so with no way out (no recalculate, server refuses).
  - q427-2 No test for a reader without manage rights on a rejected run that is still REVIEWED (wait-for-HR text, no button).
  - q427-3 `roleOfStep` relies on the history coming oldest first (server ORDER BY occurred_at, id); no test pins that order.
  - q427-4 An unreadable request on a REVIEWED run (rejected, worker not run yet) shows "waiting for the decision" for a moment.
- From PR #428 (T-0190 on behalf of an employee; claude-qa, 2026-12-16):
  - q428-1 `/time/attendance?employee=` (time module, not this card) opens the correction dialog even when the employee's name failed to load (sent for the right employee, unnamed); apply `ForChosenEmployee`'s rule there.
  - q428-2 An invalid `?for=` value is ignored with no sentence; the staff screen opens as if no employee was chosen.
  - q428-3 `/loans/manage` is in the menu only with `loans.loan.manage`; a user with only `loans.loan.request_on_behalf` reaches it from the picker, not the menu (card, missing screens 4).
- From PR #429 (T-0191 names in reports, departments of an entity, payroll run notices; claude-qa, 2026-12-16):
  - q429-1 A run notice finds its entity by (name_ar, name_en) in the request facts: two entities with the same names give the first one's id (same names shown, wrong id); a run id or entity id in the request would be exact.
  - q429-2 `GET /v1/people/org-units?legal_entity_id=` is tested at service level and by the contract job only; no HTTP test (bad uuid → 400, foreign entity → empty).
  - q429-3 The web does not use the new notice fields yet: payroll run notices now say the "someone" word (`employee` null) until the web reads `params.period` + `legal_entity` (card "For the web" 2).
  - q429-4 `reaches_entity` / `reaches_unit` read today's entity and unit of the reached employees; a past-month report of a scoped reader whose people moved shows an empty cell, not the entity of that month.
- From PR #432 (T-0154 W1 loans web; claude-qa, 2026-12-16; q432-1..2 are the must-change items of the review):
  - q432-3 `own` comes from `useMyEmployee`; when that load fails the HR actions show on one's own loan (the server refuses with OWN_LOAN and the sentence is clear); offer nothing until it is known.
  - q432-4 Reference and note lengths are counted in UTF-16 units on the web and in characters on the server; only characters outside the BMP differ.
  - q432-5 The early-payment endpoint has no guard against a payment without `change_request_id` while an APPROVED SETTLE request is open; "such a request exists → require its id" on the server would close q432-2 for every client.
  - q432-6 (second look @ 7dbd6614) `ChangeRequests` shows `settle.unread` on a failed load to every HR viewer with `onRecord`, also one whose loan offers no early settlement; tie it to the settle offer.
  - q432-7 (second look) While the requests re-load inside an open settle dialog, submit shows the saving state with no word why; a short "reading the employee's requests" line would say it.
- From PR #430 (T-0191w departments of the chosen entity, payroll run notices; claude-qa, 2026-12-16):
  - q430-1 The handover sheet's department picker still lists every entity's departments; the run knows its entity (`useUnitOptions(run.legal_entity_id)`).
  - q430-2 Payroll report with a run but no entity in the URL offers all departments; one of another entity than the run's gives an empty report with no message.
  - q430-3 "Show report" stays enabled while the entity's departments load: a submit sends the old department with the new entity, then the URL is corrected and the report asked again (a brief empty result).
  - q430-4 When the URL is corrected (department removed), filters typed but not yet applied are lost; "Clear filters" does nothing when the URL has no filters (older).
- From PRs #435 + #431 (T-0194w / T-0194 the approver sees for whom and what he decides; claude-qa, 2026-12-16):
  - q435-1 The request page reads the loan or letter only with `loans.loan.read` / `letters.letter.read`: an employee without it sees neither his own note nor purpose there (they are on his own loan/letter page).
  - q435-2 A returned loan or letter request sent again does not show note, purpose or addressee in the resubmit dialog (card, Open).
  - q435-3 #435 merged after #432 without a CI run of the combined tree (no text conflict; shared files approvals.json, approvalsUi, loansApi checked by hand); main CI after the push is the check.
  - q431-1 Open loan requests sent before T-0194 keep no `first_month` (no backfill); a decider without `loans.loan.read` sees no first month on them.
  - q431-2 On-behalf names are tested for a correction only; loan and letter on behalf, and a decider without the record right, are read in the code, not run.
- From PRs #434 + #439 (T-0193 / T-0193w loan gaps; claude-qa, 2026-12-16):
  - q434-1 Until T-0196 lands, an approved SETTLE request HR never pays blocks every unlinked early payment and a new SETTLE request of that loan; only recording it on the request (or the loan ending) frees it.
  - q434-2 PAID_MEANWHILE compares a count of SETTLED_EARLY events: any early payment after the request closes it, also a small partial one that leaves the asked amount open (the employee must ask again).
  - q434-3 Requests sent before T-0193 have no `settlements_before`: an unlinked payment recorded between their sending and approval still leaves them APPROVED (the linked/unlinked lock rule still stops a second record).
  - q434-4 The loans Excel shows 0 in the new "بانتظار الصرف" column for every paid-out loan; an empty cell would read clearer.
  - q434-5 #434 and #439 merged onto a main with T-0180 (#412) without a CI run of the combined tree: only a notebook conflict; `permission_matrix.rs`, `openapi.yaml`, `schema.d.ts` auto-merged in other hunks; main CI after the push is the check.
  - q439-1 The approval facts of a loan change show amounts and months to any decider of that request, also one without `loans.loan.read` (same as the loan request's own facts since T-0194; no reason is shown).
  - q439-2 en `col.notPaidOut` has one/other only; the `_zero` text exists in ar alone and is never shown (the row is hidden at 0).
  - q440-1 No bound on parallel payslip renders: one caller with `payroll.run.read` can start many 200-payslip Typst compiles at once on the blocking pool (no semaphore in `documents`, no API rate limit beyond sign-in); add a small render semaphore or a per-caller limit.
  - q440-2 Whole-run file: every payslip of the run (lines JSON) is read before the 200 check; a `COUNT(*)` first would refuse a large run without reading it.
  - q440-3 `RenderError::TooLarge` now maps to 400 `employee_ids` TOO_MANY also on the single-payslip routes (`pdf`, `pdf_own`), which have no such field; unlikely (one payslip ≪ 2 MB) but the code names a field the request lacks.
  - q440-4 Files above 40 payslips carry no accessibility tags (card decision, as the handover report); note it in the contract text so the web can say so.
  - q440-5 Merged onto a main with #434/#439 without a CI run of the combined tree: `permission_matrix.rs`, `openapi.yaml`, `schema.d.ts` auto-merged in other hunks; main CI after the push is the check.
- From PR #436 (T-0195 report files warn as the screens; claude-qa, 2026-12-16):
  - q436-1 The dates inside file notes (rules date, «محسوب حتى») are ISO `YYYY-MM-DD`; the screen shows `dates.civil` (dd/mm/yyyy). Same date, different form.
  - q436-2 The attendance screen shows «محسوب حتى» whenever `computed_to` is set (also at the period end); the file only when it ends earlier. Choose one rule for both.
  - q436-3 The handover sheet (`render_printed`) carries no run-status note; check that it can only be made for an approved/locked run, or add the note.
  - q436-4 No T-0195 file has been opened in Excel: check in the next demo walk that the bold notes above the header read well (RTL, long text over empty cells).
  - q436-5 The web `DisciplineReportPage.tsx` still shows the violation code column (the card's web follow-up); the file no longer does.
  - q436-6 #436 (CI green at c3c8f6fd with #412) merged onto a main with #434/#440 without a CI run of the combined tree: `loans.rs` and `reports_db.rs` auto-merged, #434 only adds a loans column and test, no overlap with T-0195 words or notes; main CI after the push is the check.
- From PR #446 (T-0201..T-0215 gap cards, roadmap 1.2; claude-qa, 2026-12-16):
  - q446-1 Card IDs T-0058 and T-0109 each have two card files under `tasks/` (on main before #446); give one of each a new ID or a suffix.
  - q446-2 QUALITY A.9 ("a first-time user finds it without help") needs a named check: who tries it, and where the result is recorded.
- From PR #444 (T-0197 PR 1 of 3, run table entries, web; claude-qa, 2026-12-16):
  - q444-1 Taking a wrong entry back: the «لم يُحسب بعد» mark in the row is not a button; deleting is only in the «البنود» tab. A first-time user who typed 5000 instead of 500 won't find the undo from the table (PR 2 plans entries on a click; make the mark open them).
  - q444-2 The OVERTIME cell is in SAR while its mark shows hours (`+2:00`); write the unit beside the mark («ساعات») so it is not read as riyals.
  - q444-3 The «+ إضافة» mark sits in the "allowances" total column; after recalculation the one-off amount is inside that total with no trace of which part it is. A short note or a tooltip would help (PR 2's per-name columns may solve it).
  - q444-4 Deletions are known only on the screen they were made on (card "Server lacks"); after a reload the bar can show "changed" with no count. Server count of uncalculated changes (T-0198).
  - q444-5 `isUncalculated` compares `created_at > calculated_at`; an entry saved in the same millisecond as a calculation that did not include it would show as calculated. Server-side `included_in_calculation` flag would remove the guess.
  - q444-6 Before the first calculation the DraftTable lists the first 200 active employees of the company (directory limit), filtered per legal entity; a big entity can miss people (message shown). Server list of who is in the run (T-0198).
  - q444-7 Not checked by qa: a run with several hundred rows in a browser, a real phone, a screen reader; key press in search re-renders only the table (state is local, no refetch) by reading, not measured.
  - q444-8 #444 merged onto a main whose only code change since the branch was `packages/api-client/src/schema.d.ts` (+62, #440 types, unused by #444); no CI run of the combined tree before the push, main CI after the push is the check.
- From PR #441 (T-0198 item 2, one entry for several employees + q440-1..4; claude-qa, 2026-12-16):
  - q441-1 No test of two bulk calls with one key at the same moment; safe by reading (key check after the run's `FOR UPDATE` lock; other run → per-tenant unique index → KEY_REUSED). Add a two-task test.
  - q441-2 A single-entry call that reuses a bulk call's key for its first (smallest-id) employee with the same content answers 201 with that entry (replay), not KEY_REUSED; nothing is stored twice.
  - q441-3 `pdf_many`: payslips recalculated between the people query and the read answer 429 BUSY; a 409 conflict ("calculated again, try again") would name it truer.
  - q441-4 The payslip-file places are a process-wide static: with several API replicas the "2 per server" limit is per replica.
  - q441-5 `employee_ids` TOO_MANY counts before de-duplication (501 ids with repeats are refused although ≤ 500 people).
  - q441-6 Main gained #415 (people crate, routes, permission matrix, contract) while the push waited for the release run: main merged into the branch (eef8d4a2) and CI was green there before the merge; main CI after the push re-checks.
- From PR #451 (T-0197 cell entries with delete; claude-qa, 2026-12-16):
  - q451-1 #451 CellEntriesDialog: when the deleted entry was the only uncalculated one but calculated ones stay, the «+N لم يُحسب بعد» opener is gone and focus goes to the row «+», not to the still-present «أُدخل هذا الشهر» button; minor.
  - q451-2 #451 «أُدخل هذا الشهر» sums what was entered, which may differ from the column's calculated amount (deduction limit); the card decision says so, but the screen gives no hint why the two numbers differ — one line of help would do.
  - q451-3 #451 no edit in the list: correcting 5000→500 is delete + add again (two dialogs); the dialog text says so. Edit-in-place is a later card if users ask.
  - q451-4 #451 the removed mark (-5,000.00 لم يُحسب بعد) is plain text; only the bar above the table says the deleted item stays in the net until recalculation.
  - q451-5 #451 first local merge (38f5b0d7) predated #441 on main → redone on main 4c76450c (#415 + #441), joined in one push with #442/#452; CI ran per PR head (65327b8c), not on the joined tree; shared web files checked by reading.
- From PR #442 (T-0198 item 5, department / job title / payment method with the payslips of a run; claude-qa, 2026-12-16):
  - q442-1 `payment_method` (an IBAN is on file: yes/no) is shown to every holder of `payroll.run.read`; never the number. Fine for payroll staff; name it in the permission matrix text so a role editor knows.
  - q442-2 The facts are "as recorded today", not frozen at calculation: a locked run of last year shows today's department and title. The contract says so; the screen does not.
  - q442-3 No test with a second tenant's employee id in `row_facts` (safe by reading: `e.tenant_id = $1` + RLS `TenantTx`, ids come from this run's own payslips).
  - q442-4 Merged in one push with #451/#452; CI ran on the PR head c9602f98, not on the joined tree; `openapi.yaml` / `schema.d.ts` auto-merged, one `PayslipEmployee` each (by reading).
- From PR #452 (T-0197 part 2: tick employees, print payslips, one entry for many, facts in the row; claude-qa, 2026-12-16):
  - q452-1 `RunEntriesInput` and `PayslipEmployee` are hand-written in `payrollTypes.ts`; #441/#442 are on main now → use `Schemas[...]` and drop the "missing before #442" optional `employees`.
  - q452-2 `namesOf` joins names with the Arabic comma «، » in the English UI too.
  - q452-3 "Print chosen" sends only ticked people that have a payslip; a ticked person without one is left out silently and the done count is lower than the bar's count, with no name given.
  - q452-4 The group total (`amount × count`) is a JS float, rounded only by `formatSar`; display only, the body sends the single amount.
  - q452-5 The PR was still a draft; merged on orch's instruction after review. CI ran on the PR head c70e6f97, not on the joined tree.
  - q452-6 Not checked by qa: a browser, a phone, a screen reader, a real run over 200 people (file parts), the PDF content.
- From PR #419 second look + merge (T-0111 F3; claude-qa, 2026-12-16):
  - q419r-1 `leave` can run twice (auto-close when the files arrive + a click), so `onSaved` is called twice; harmless today (the parent rebuilds from the same items), fragile later.
  - q419r-2 Not checked: whether holders of `payroll.run.read` limited to one legal entity can open files of another entity's run entry.
    ANSWERED 2026-12-16 claude-qa: no. `entry_files.rs:51-62` asks `Caller::require` (`access/src/lib.rs:180`, scope ALL only; `scope.rs:394` LegalEntity does not cover Target::Tenant); `payroll.run.*` are not scoped (`access/src/catalog.rs:93-96`). A one-entity holder reaches no run and no file at all (404). Product gap, not a fault: payroll per legal entity cannot be given today.
- From PR #443 (T-0170 part 1, entries of an open run from one Excel file, server; claude-qa, 2026-12-16):
  - q443-1 A file with refused rows still saves its READY rows, all or none (card flow, step 3; orch confirmed 2026-12-16). Holds: the check lists the refused rows with reasons before saving, the `check` fingerprint stops a save that differs from what was shown, and one transaction means nothing is half saved.
  - q443-2 A row equal to an entry typed by hand (same employee, kind, name, amount, note) is ALREADY_SAVED and never added; a wanted second identical entry needs another note. Say so on the upload screen.
  - q443-3 A number cell is accepted within 1e-4 of a whole halala (`workbook.rs` `scaled`): a formula result such as 100.000001 is taken as 100.00. Safe for money (below one halala), but it is the one place where a value is not read as typed.
  - q443-4 A negative amount is OUT_OF_RANGE with no hint that a deduction is written as a positive number of kind «حسم».
  - q443-5 A date cell or `#N/A` gives INVALID_VALUE without saying "a date is not an amount".
  - q443-6 `payroll.run.manage` is company-wide only (see q419r-2); no per-entity import.
  - q443-7 Main merged into the branch twice: 772e647d (#419; `payroll/src/lib.rs` module list, both kept) and, after #450 landed, main + #454 again (head 3d9fa895) (`routes.rs` and `permission_matrix.rs` both kept; `days: None` added to the two `RunEntryInput` literals for #450's new field; backend notebook both kept). ci-gate on 3d9fa895 before main was pushed. A days entry stores no amount, so it never matches a file row (value 0).
  - q443-8 Not checked by qa: a real Excel/LibreOffice/Google Sheets file, a 1,000-row file's time, the template opened on a phone.
- From PR #449 (T-0148 W2, automatic task rule screens, web; claude-qa, 2026-12-16):
  - q449-1 "When a request is approved, open a task for that person, due in 3 days" is buildable alone, but «لمن» starts on «من يحمل دورًا»; "that person" is «الموظف المعني نفسه», the 4th choice. Consider SUBJECT first for REQUEST_APPROVED.
  - q449-2 The title hint and the UNKNOWN_PLACEHOLDER error show the token `{employee}` to the user; a button «إدراج اسم الموظف» would hide it.
  - q449-3 «الكيان» / «الكيانات» in the condition is the word a first-time HR user does not know; «الشركة (السجل التجاري)» is clearer.
  - q449-4 A step limited to a leaving reason or contract type is shown as "does not open now" (`step_skipped`); not checked whether the form lets a user add such a step.
  - q449-5 The settings-hub card exists only on the web (`needs`), the server's hub does not list it; remove `needs` when it does.
  - q449-6 Merged with only the web notebook conflicting (both kept, renumbered §43); `mockApiClient.ts` auto-merged. CI ran on the PR head 1922918f, not on the joined tree.
  - q454-1 PR #454 (API routes in groups; claude-qa 2026-12-16): pure split, same routes in the same order; guard test builds `documented()` on a 1 MiB thread. Merged before #443; #443's four routes auto-merged into `payroll_routes`. CI ran on the PR heads, not on the joined tree.
  - q449-7 Not checked by qa: a browser, a phone, a screen reader, the English screens by eye, the server's rule engine end to end.
  - q419r-3 The bulk save of #441 answers a replay with `file_count: 0` (no `count_files` there); a bulk entry gets no files at creation, so only a later replay could show 0 for an entry that has files.
  - q419r-4 A group entry (#452) shows no file field: decided in the merge (a file belongs to one entry); add files per entry afterwards from the cell list.
- From PR #447 (T-0198d migration 0043, blob bf860d45; claude-db sign-off, 2026-12-16):
  - d447-1 `payroll_run_entries.version` is only `>= 1`; the DB does not refuse a version that goes back or stays the same (same as roles/0031). Trigger `NEW.version = OLD.version + 1` would make a lost update visible.
  - d447-2 `payroll_run_children_check_open` reads the run status without a lock; the coming entry-UPDATE API (T-0198 item 3) must take `lock_status` (FOR UPDATE) and `mark_stale` like insert/delete, else a correction racing `review` leaves a run approved with old payslips.
  - d447-3 0043 drops the 0020 amount CHECK by its generated name `payroll_run_entries_check1`; no catalog test asserts the OVERTIME↔overtime_minutes CHECK of 0020 is still there.
- From PR #450 (T-0198 item 3 change an entry + T-0198d work days, 0043; claude-qa, 2026-12-16):
  - q450-1 Days taken off by hand carry no dates, so nothing stops HR from taking off a day that is already an ABSENCE / UNPAID_LEAVE line (same day deducted twice); both lines show on the payslip. Add a warning when absent + unpaid + whole sick days + days_deducted > employed_days, or dates on the entry.
  - q450-2 No limit on the sum of day entries per employee (each 1–31): `days_paid` can go above the month or below 0; only MANUAL_DEDUCTIONS_OVER_HALF_WAGE / NET_NEGATIVE warn.
  - q450-3 Days added to a part-month employee are paid at the full monthly wage / 30 while the part month uses calendar days (card question 2, legal: UNVERIFIED).
  - q450-4 `update_entry` is right-checked with tenant-wide `payroll.run.manage`, like add/delete: no legal-entity scope of the right (as q419r-2).
  - q450-5 The same change sent again answers 200 without checking `expected_version` and also on a closed run (by design, documented); a client cannot tell a repeat from a no-op change.
  - q450-6 d447-2 is met: `update_entry` takes `lock_status` (FOR UPDATE) and `mark_stale`. q419r-3 is fixed by #450 (`count_files` on the bulk replay). d447-1 still open (no DB check that version only grows).
  - q450-7 Not checked by qa (low-memory session, no local cargo/Docker): tests were not run locally; CI ci-gate green on e5cea22f (rust, isolation, contract, e2e) is the proof. Printed payslip PDF with day lines not looked at.
- 2026-12-16 claude-qa, fast lane #457 (T-0197 bar test) + #455 (T-0197 PR 3) + #422 (T-0149 confirm, web), all APPROVE + merged:
  - q457-1 Server: entries and calculations are stamped with `now()` (transaction start); an entry that waits for a running calculation's lock can get an earlier time and is then not marked in its cell (needs_recalculation stays right). Stamp with `clock_timestamp()` or compare versions, not times.
  - q457-2 `without` uses `printable.includes` inside a filter (n² for 500 ticks); a Set is enough.
  - q455-1 `RunEntryUpdate`, `WorkDays`, `UnpaidDays`, `UnpaidReason`, `RunEntry.days/version` are hand-written although the generated ones are on main (checked: they match the contract); replace with `Schemas[...]`.
  - q455-2 After "changed meanwhile" a second save sends the new `version` and replaces the other person's change on purpose; the form keeps the typed text but does not show which fields differ from the new content.
  - q455-3 A double press sends the PATCH twice before `saving` renders; harmless (the server answers the same change again with 200), but a ref guard would make it one request.
  - q455-4 Days → amount: the web sends `amount` (+ name/code) only; that the server then clears `days` was not checked by qa (server test of #450 not re-read).
  - q422-1 `diff.excused` reads «بعذر بلا حسم» / "excused, no deduction" while payroll still deducts an excused absence unless a leave is recorded or the time completed (`payMeanwhile`); a reviewer without manage does not see `payMeanwhile`. Say «بعذر» only, or show `payMeanwhile` to all.
  - q422-2 `navigate()` scrolls to top when the path differs; a `Link` to `/same#anchor` counts as another page (pathname has no hash) and jumps to the top. No such Link today (anchors are plain `<a>`).
  - q422-3 No focus move on a route change (pre-existing): a screen reader stays on the clicked menu link after a new page; focus the new `h1` (or announce the title).
  - q422-4 Not checked by qa (low memory: no vitest, no build, no browser): CI ci-gate per PR head is the proof; the three merged together were not built as one tree before the push (main CI after the push is the proof).
- 2026-12-16 claude-qa, fast lane #466 (T-0197 walk 6 faults, web) + #459 (T-0216 days-by-hand warnings) APPROVE + merged, with #460 and records/qa-walk6 (documents):
  - q466-1 q422-1 is closed by #466 (excused = «بعذر، ويُحسم ما لم تُسجَّل إجازة»); completing the time also stops the deduction, the text names leave only.
  - q466-2 The new menu tests scroll with the mouse wheel only; no touch-swipe test and no check that the open menu stops the page behind from scrolling.
  - q466-3 Focus trap and focus return of the phone menu rely on Radix Dialog (unchanged by this PR); no e2e asserts them.
  - q466-4 `OvertimeRate` derives the hour value as amount×60/minutes, rounded; with T-0218 (divisor 8 vs 9.6) the shown rate will change; keep it derived from the line, never recomputed in the web.
  - q459-1 The two warnings' texts name absence and unpaid leave but not unpaid sick days, which also count toward both (`sick_reduced` at 100 %).
  - q459-2 Days added by hand do not lower `not_paid` for the "over employment" sum (an absence given back still counts); the warning can show when nothing is deducted twice.
  - q459-3 The web shows the warning code text only; it does not open the days by hand from the warning (card's "For the web" part not built).
  - q466-5 Not checked by qa (low memory: no cargo, vitest, build or browser): CI ci-gate per head is the proof (e2e job 153638317473: the three menu tests passed, 79 passed); the four merged together were not built as one tree before the push (main CI after the push is the proof).
- 2026-12-16 claude-qa, fast lane review only (no merge) #448 (T-0170 p2) + #463 (T-0196) + #445 (T-0200 s1) + #469 (T-0199 follow-up), all APPROVE:
  - q448-1 A rename may give `name_ar` the same key as another name's `name_en` of the same kind (only `match_key` is unique); the file import then picks the Arabic one silently. Refuse it (NAME_TAKEN) or check both keys.
  - q448-2 Entries of a sent/locked run show the name saved with the entry, its payslips the name current at calculation: after a rename before calculation the two screens differ for the same line.
  - q448-3 #448 conflicts with main → no CI ran at 659ff3d3; the integration branch must be green before main.
  - q463-1 `correct_disbursement` has no loan status gate (also CANCELLED/COMPLETED loans); confirm intended.
  - q463-2 `withdraw` notifies nobody: HR waiting to pay the approved early payment is not told it was withdrawn.
  - q445-1 `people.personal.*` are checked with scope ALL only (fail closed): a unit HR officer cannot be given private access for his unit; decide if `require_for(Target::Employee)` is wanted.
  - q445-2 Dependant `birth_date` (+ Hijri) is plaintext while name/ID are sealed; record the decision (claude-db/security).
  - q445-3 `apply_due` stops at MAX_DUE per run; the rest waits an hour with no alert if the backlog persists.
  - q469-1 RECEIVED rows are cut also for a caller who is assignee/reader of the same task (full view only via MINE/ALL); UX note.
  - q469-2 A receiver still sees the task title, which a rule template may fill with the employee's name; keep employee names out of rule titles or cut the title too.
  - q469-3 CI red at d0995d76 is inherited (migration gap 0045 without 0042–0044 as on base #438; flaky runTable bar test fixed by #457); integration branch CI is the proof.
- PR #438 T-0199 slice 1 (claude-qa, 2026-12-16, head 4c24e587, fast lane APPROVE):
  - q438-1 A receiver's view (`only_result`) still carries `subject` (employee ref) and the title rendered with the subject's name; decide if a receiver should see who the task was about (D-level choice, not a leak of the request).
  - q438-2 The assignee of a later line reads `previous_results` of every earlier line of the run, also answers HR did not send to him (`result_to`); make it a rule option or document it as intended.
  - q438-3 `result_receiver_ids` keeps a member who later leaves; harmless while a suspended member cannot sign in, but filter on read like `pools::members` does.
  - q438-4 A lost race on `tasks_rule_source` (insert ON CONFLICT) may still use a task number from `task_counters` → a gap; check against the gapless-number test once 0044 lands.
  - q438-5 One failing rule fails the whole APPLY job of the event (all rules, retried 10 times, then nothing); the approval itself is untouched, but other rules' tasks wait/lose with it. Isolate per rule (savepoint) and log the run as failed.
  - q438-6 `tell_receivers` truncates over 200 receivers with a warn only; the rule editor should refuse a role pool larger than that, or tell HR.
  - q438-7 Not checked by qa (low-memory session): no cargo/tests/Docker run locally; proof = CI run 49744080442 (same head, migration renumbered). OpenAPI/schema.d.ts auto-merge with main not regenerated by qa.
- Migrations 0044 (#448), 0046 (#445), 0047 (#463) — claude-db sign-off 2026-12-16, no blockers (ai-workspace/reports/reviews/2026-12-16_claude-db_signoff-0044-0046-0047.md):
  - d448-1 A stopped name (`stopped_at`) is refused for new entries only by the api; the database does not check it. Fine while entries copy the name; add a trigger if another writer appears (claude-backend).
  - d448-2 A rename that gives a `match_key` already used by another name of the same kind hits the unique key (23505); the api must answer it as "name exists", not 500 (claude-backend).
  - d445-1 app_worker gets INSERT/UPDATE/DELETE on the personal tables (A1.2 parity); no worker job needs them. Narrow when the worker grant set is revisited (claude-db).
  - d445-2 An ARCHIVED work location can still be set on an employee or a change; only the api stops it (claude-backend).
  - d445-3 The 0046 header says "Written by claude-db"; this sign-off came from another claude-db session that did not write it (independence note for claude-orch).
  - d463-1 On a decided or closed loan change request, outcome_code, decided_at and approval_request_id can still be updated (0036, pre-existing); "a closed request stays as it was closed" holds for closed_* only. Freeze them when the trigger is next touched (claude-db).
  - d463-2 A payout correction can be inserted for a loan without a recorded payout (disbursed_on NULL or payout_required false); only the api stops it (claude-backend).
  - d463-3 Re-adding loan_events_kind_check scans the table under ACCESS EXCLUSIVE; small table today. Next time: NOT VALID, then VALIDATE (claude-db).
- 2026-12-16 claude-db sign-off of PR #438 (T-0199 slice 1, migration 0045):
  - d438-1 `tasks.result` / `result_facts` / `result_receiver_ids` stay UPDATE-able after a close (no trigger freeze, app only); consider freezing them outside the close step.
  - d438-2 `task_rule_runs_once` is (tenant, rule, source_ref) without `event_code`: if a rule's event is edited, a later different event on the same request is a silent no-op. Confirm intended or add `event_code`.
  - d438-3 `tasks.result_receiver_ids uuid[]` has no FK (arrays cannot have one): membership ids are checked by the app only.
- 2026-12-16 claude-qa, joining of #470 (integration 0044–0047) + #462 (absence 11–14 days), both APPROVE + merged:
  - q470-1 Main gained #466/#459/#460 after the branch base 6ef502b3; merged onto main without a CI run of that exact tree (only the backend notebook conflicted). #459's new test uses helpers that exist at the base and no struct the parts changed; main CI after the push is the proof.
  - q470-2 `schema.d.ts` and `openapi.yaml` auto-merged with main's T-0216 doc lines (different region); not regenerated by qa, the contract drift check on main CI is the proof.
  - q462-1 A company seeded before the fix keeps the old Arabic/English name of `absence_day` ("…يحسم أجر يوم الغياب أيضاً"); only the penalties of `absence_11_14_days` are corrected on use.
  - q462-2 `correct_absence_11_14` runs one UPDATE on every `seed_defaults` call (every list/record) for ever; harmless, but a one-off migration or a done-flag would stop it.
  - q462-3 Row 14's 2nd step stores "defer promotion" only; the dismissal warning under Art. 80 is HR's own letter (comment says so); no reminder in the product to write it.
- 2026-12-16 claude-qa, fast lane PR #465 (T-0170 web part 1, entries from one Excel file) @ 39cc16c7, APPROVE + merged:
  - q465-1 The Arabic overtime sum says «عمل إضافي» while the rest of the dialog and the run say «وقت إضافي»; use one word.
  - ~~q465-2~~ CLOSED on the server by T-0170 part 3 (`ready_overtime_minutes`; the web still has to read it). The overtime total before saving is summed in the web from the READY rows; the contract has `ready_additions`/`ready_deductions` but no `ready_overtime_minutes` — add it so every total shown comes from the server.
  - q465-3 No web test covers a save without an answer followed by 409 CHANGED on the second press (the lost save went through, so the READY rows differ): the code re-checks, but the "changed" warning then hides that the first press did save.
  - q465-4 Not checked by qa (low memory: no node_modules, vitest, build or browser): CI ci-gate at 39cc16c7 (node, e2e) is the proof; the merge with main ee116c2b (#466/#459/#470 incl. #448, same PayrollRunPage, locale and contract files) was read, not built; the entry-file contract is unchanged there (main CI after the push is the proof).
- 2026-12-16 claude-qa, PR #468 + #471 (T-0200 web W1/W2), fast lane APPROVE:
  - q468-1 Home PUT (full replace) spreads the home data read when the part was opened, not re-read before save: a second HR user's edit of another home part in between is overwritten (lost update). Re-read before PUT, or an ETag/version on `/home`.
  - q468-2 Employee edit form re-reads only unit/position/manager before the full-replace PUT; other fields are still last-writer-wins. Server rule in the T-0200 card (missing = keep, change = 409) is the real fix.
  - q468-3 Dependant `identity_number` comes back in full and is masked only on screen (last 4); consider masking in the API response unless the full value is needed.
  - q471-1 `useRecordForm.onSubmit` has no in-flight guard: Enter pressed twice before re-render can POST a job change twice; server refuses the second (ALREADY_WAITING / NO_CHANGE), but a guard (or idempotency key) avoids the confusing error.
  - q471-2 Manager picker loads 200 active employees on every dialog open; search box only after `has_more`. Fine now; watch for large companies.
- 2026-12-16 claude-qa, PR #458 (T-0199 web slice 1, with #453 #456), fast lane APPROVE + merged:
  - q458-1 A `result_only` task still renders the header area through the normal path; it relies on the server's nulls (subject, due, record, actions all empty). A web test that a receiver page shows no due date and no record link even if the server sent them would pin it.
  - q458-2 `RECEIVED` rows: the web hides subject/due/priority, but the list keeps the RECORD proof hint guard by state only; harmless now (DONE only), keep the list on `told` checks if open rows are ever added.
  - q458-3 `reconcile` empties a whole complex condition when one `result.*` key changes meaning; the save then asks for a new one. Acceptable, but the admin loses the rest of that condition without a notice.
  - q458-4 T0199-W6: the summary has no count for "نتائج أُرسلت إليّ", so its tab shows none; a `received_unread` count would help a first-time user notice it.
- 2026-12-16 claude-qa, PR #477 (T-0196 web: payout correction, close/withdraw an unpaid early payment), fast lane APPROVE + merged:
  - q477-1 `useLoanSave` guards a second click by the `saving` state (button disabled after re-render), not a ref; the server refuses a repeat (STALE / NOT_OPEN), same pattern as q471-1.
  - q477-2 The withdraw dialog reuses `closeRequest.money` and `closeRequest.keep`; HR sees the employee's optional withdraw text under «سبب الإنهاء». Own `withdraw.*` keys would read clearer.
  - q477-3 `Corrections` list keys by index; harmless while corrections are insert-only and append-only.
  - q477-4 Not checked by qa (low memory, no node_modules): no vitest/tsc/browser locally; proof = CI run 49874759858 at 7f207318 (node, e2e, contract green). The merge with main (only claude-web notebook conflicted, both kept) was not built as one tree; main CI after the push is the proof.
- 2026-12-16 claude-qa, PR #476 (T-0222 web faults of walk 7), fast lane APPROVE + merged:
  - q476-1 "كان … سيصبح …" sums only the edited entries of the cell; unchanged entries stay in a separate grey mark. Correct, but a first-time user may read "كان" as the whole cell: consider the cell total in the was/will-be mark.
  - q476-2 Return to row: no test drives the browser's Back itself (only unmount and render again); and a payslip visited, then another page, then the same run's table still jumps to that row once.
  - q476-3 `attachments.advice.check_failed` (ar) is three sentences in one hint; shorten once the server can check a file again (T-0222 server item 2).
  - q476-4 Leave dialog: `overBalanceOf` and `countedOf` rely on `employeeName` being set whenever `employeeId` is; no test for an empty name.
- 2026-12-16 claude-qa, PR #478 (T-0222 server: PDF words, unusable file count, check a file again), fast lane APPROVE + merged:
  - q478-1 `check_again` on a status value this version does not know (`status()` falls back to ScanFailed) ends in 500 (guarded UPDATE moves 0 rows); a 409 would be clearer.
  - q478-2 The PDF's LRI/PDI around "31 + 1" is asserted in the inputs only; nobody looked at the rendered Arabic PDF (glyph-free isolates assumed). Look once by eye.
  - q478-3 `unusable_file_count` is optional in the contract (`serde(default)`): the web must read a missing value as 0.
  - q478-4 Not checked by qa (low memory): no cargo/Docker locally; proof = PR ci-gate green at 06ef0e10.
- 2026-12-16 claude-qa, PR #479 (T-0221 web: take back an approved leave), fast lane APPROVE + merged:
  - q479-1 `useMayCancelLeave` needs `/v1/leave/me` ready: an HR admin with no employee record of his own is never offered the action (the server would allow it). Offer it when `me` says "no employee".
  - q479-2 Arabic: "من 10 إلى 300 حرف" / "في 10 إلى 300 حرف" → "حرفًا"; and "my requests" still says "approved" for a taken-back leave (card Open). Tests not run by qa (no node_modules); proof = CI green at 1d8056f2.
- 2026-12-16 claude-qa, PR #467 (T-0218 overtime hour, server), fast lane APPROVE + merged:
  - q467-1 The payslip fact `late_minutes` stays the uncapped month total while the LATE line now uses the per-day capped sum (`late_within_the_day`): a day late over its length shows more minutes than were charged. Store or show the counted minutes too.
  - q467-2 `runs::load` now runs the outdated-overtime query on every load of a CALCULATED run (and `list` once per page); cheap today, but a flag written when the setting changes (or kept on the run) would avoid the JSONB scan.
  - q467-3 The day length for the late cap is integer minutes (`weekly_hours×60 / work_days`, floor); 40 h over 6 days = 400 exact, but 45 h over 7 would drop 0.57 min a day (in the employee's favour).
  - q467-4 Work days per week now come from the employee's standing pattern, which also changes the minute wage of LATE for an employee whose pattern differs from the company week (intended by the card); no DB test asserts the LATE figure for such an employee, only OVERTIME.
  - q467-5 Web part open (card): setting screen with the >8 h notice + confirmation, the `overtime` basis on the payslip line, ar/en, phone width; the payslip PDF does not show the basis either. CONTRACT for a day over 8 h awaits a labour lawyer (decided).
  - q467-6 Not checked by qa (low memory: no cargo, no DB tests, no build): CI ci-gate at 74843539 is the proof; the merge with main's T-0216 changes in calc.rs/payslips.rs/work_days.rs/openapi was checked by reading only (every PayLine/EmployeeMonth literal sets the new fields); main CI after the push is the proof.
- 2026-12-16 claude-qa, PR #473 (T-0220 safe employee edit, server), fast lane APPROVE + merged:
  - q473-1 Change history list/page answers manager names to every `people.employee.read` holder, a scoped one too (same exposure as the existing person refs there); create/cancel already require an unscoped grant (`has_all`).
  - q473-2 The web form (#468) re-reads unit/position/manager right before the PUT; a job change in that gap gives 409 `USE_EMPLOYMENT_CHANGE` shown as a generic error. claude-web: leave the three fields out of the PUT (card note) — also closes q468-2's placement half.
  - q473-3 The legal entity still moves through the PUT (TRANSFER event, today) and not through an employment change; out of scope of the card, decide whether it should follow the same rule.
  - q473-4 Not checked by qa (low memory: no cargo, no DB tests, no build, no browser): CI ci-gate at f0d66a95 (rust, contract, isolation, e2e) is the proof; merged onto main ec242f6d (#467) with only the backend notebook conflicting (both kept); main CI after the push is the proof.
- 2026-12-16 claude-qa, PR #472 (T-0217 + T-0219 + web, with #461 #464), fast lane APPROVE + merged:
  - q472-1 (T-0223, in review) Race at send/lock: contract, leave, punch and settings changes do not take the run's row lock (only loans meet it via LockedMonths); under READ COMMITTED a change committed between the check's read and the lock's commit is not seen (window = one calculation). Take the run lock (or a month lock) in those writers, or re-check after FOR UPDATE.
  - q472-2 Send and lock now contain a full calculation; time with 200 employees not measured (known).
  - q472-3 Unfinished month where nobody had punched: the check counts attendance to yesterday, so the first punch since the calculation refuses with ATTENDANCE_CHANGED; right for that person, the text could say "a punch was recorded".
  - q472-4 Web `lateDifferences` joins before/after by employee_code; a code changed between the two calculations shows as removed + added.
- 2026-12-16 claude-qa, PR #475 (T-0197 PR 4, the employee's panel, web), fast lane APPROVE + merged:
  - q475-1 The source of a payslip line is guessed on the web from its code (`lineSource.ts`); a new module code reads «بند ثابت للموظف» until added there. A `source` per line from the server would end the guess.
  - q475-2 A line with `name_ar` is always «أُدخل هذا الشهر»; a fixed component that ever carries its own Arabic name would be mislabelled.
  - q475-3 Two lines of one code: the entry note is matched by equal amount; two entries of the same code and amount with different notes show both notes on both lines.
  - q475-4 Before the first calculation the panel shows no job/department/payment (`about=""`) although the directory knows some of it.
  - q475-5 An edit made in another tab or before a reload is not "pending" in the panel (screen-local marking; the entry has no `updated_at`).
- 2026-12-16 claude-db, PR #474 (T-0221 server, 0048 blob a0389ffb), fast lane APPROVE:
  - d474-1 Take-back publishes `record.state_changed` for `REQUEST`, which cancels tasks LINKED to the approval request but not those only sourced from it (`source_ref`, rule line without a record link): such open tasks stay open. Also cancel by `source_ref` for the take-back (a dedicated event or a flag).
  - d474-2 The REQUEST record gets state `CANCELLED` while the approval itself stays APPROVED: a rule task waiting for proof state CANCELLED on a REQUEST would be closed PROVEN. Edge; name a distinct state or skip `prove` for REQUEST.
  - d474-3 No test drives the engine from the LEAVE_REQUEST event itself (only REQUEST); the code path is shared (`cancel_source(None, Some(link))`), add one test.
- 2026-12-17 claude-qa, PR #491 (T-0170 web part 2, the page of the company's names), fast lane APPROVE + merged:
  - ~~q491-1~~ CLOSED by T-0227 (#532): The payroll settings link to `/payroll/names` (`settingsSections.ts`) and the entry form's `EntryNamesLink` are shown without checking `payroll.run.manage`; the menu hides it and the server answers 403 (denied state), but a holder of payroll settings without the right is offered a dead link. DONE in the web (T-0227).
  - q491-2 `/payroll/names` is not guarded as a route (ROUTE_PERMISSIONS only hides menu items, as for every route); opened by URL without the right it relies on the server's 403.
  - q491-3 NAME_STOPPED in the Excel check is in the mock and the ar/en texts only; no web test drives a file row with a stopped name.
  - q491-4 The names are read again on every `visibilitychange` to visible, also when the person returns from any other tab; cheap (one GET, debounced), but only needed after the names page.
  - q491-5 Not checked by qa (low memory: no node_modules, vitest, build or browser): CI ci-gate at aa3cda84 (node, e2e, contract) is the proof; merged onto origin/main 49c93325 which was the PR head's own base (no other change).
- 2026-12-17 claude-qa, PR #493 (T-0201 slice 1, salary table filters/columns/sorting + nationality), fast lane APPROVE + merged:
  - [done: T-0201 slice 2] q493-1 "Print all payslips" still prints the whole run while a filter is on; right per spec, but the button does not say "whole run" then, next to a table and total of only those shown. Add "(whole run)" or a count while `partial`.
  - [done: T-0201 slice 2] q493-2 `viewKey(undefined)` falls back to `datropix.payroll.table.local`: one shared key for any not-signed-in state (in practice unreachable on this page, which needs a session); drop saving when there is no membership.
  - [done: T-0201 slice 2] q493-3 Ticked people hidden by a later filter stay chosen (the bar shows the hidden count, existing feature); no web test drives "tick all under filter A, switch to filter B, add one entry" and checks the request carries exactly the A people.
  - [done: T-0201 slice 2] q493-4 No web test covers that send/lock texts stay "whole run" while a filter is on (they live in the page header, untouched by the filter; read only).
  - q493-5 Not checked by qa (low memory: no node_modules, vitest, cargo, build or browser): CI ci-gate at d9d4217c (rust incl. payroll_db nationality asserts, node, e2e, contract, isolation) is the proof; merge onto origin/main f5d0f0c7 had one conflict, in the claude-web notebook only (both sides kept, renumbered §52); i18n JSON parsed after the merge.
- 2026-12-17 claude-qa, PR #514 (T-0201 slice 2, amount parts + salary table as Excel + print those shown), fast lane APPROVE + merged:
  - q514-1 (web part CLOSED by T-0227 #532, rest open) The Excel DIFFERENCE column: when last month's run exists but has no payslips yet (draft, never calculated), every row reads "ليس في مسير الشهر السابق" instead of staying empty; same rule as the comparison endpoint, but misleading. Treat a previous run without payslips as "nothing to compare with". Screen DONE (T-0227). **Open, claude-backend**: the Excel column (`payroll/src/run_table.rs`): a previous run without payslips = no previous run. **Server done in T-0230.**
  - q514-2 Not checked by qa (low memory: no node_modules, vitest, cargo, build, Excel or browser): CI ci-gate at e1eae9e8 is the proof; the merge onto origin/main c4f62bba had a code conflict in `PayrollRunPage.tsx` (main's "money in doubt" checkbox vs the PR moving "print all" into `RunTableActions`; kept the checkbox, dropped the old button) and one in the claude-web notebook (both kept, renumbered §58). The merged result is proven by main's CI only.
- 2026-12-17 claude-qa, PR #482 (T-0222 web part 2: files nobody can open, check a file again), fast lane APPROVE + merged:
  - q482-1 No web test asserts that "أعد الفحص" is absent when `readOnly` (closed run / no right to attach); the gate is `!readOnly` in `AttachmentRow`, and the server refuses anyway (#478).
  - q482-2 The check-again button uses `aria-disabled` only (onClick still fires); the second press is stopped by `busy` in the queue (tested), but a real `disabled` look while sending would be clearer.
  - q482-3 `RECORD_CLOSED` became `RUN_CLOSED` (payroll words in the shared attachments box): a second owner whose record closes needs its own code and text.
  - q482-4 Not checked by qa (low memory: no node_modules, vitest, build or browser): CI ci-gate at fa69396e is the proof; merge onto origin/main had one conflict, in the claude-web notebook only (both kept, renumbered §53); code auto-merged, `hasFiles` checked to be the only file-count test left in `web/src`.
- 2026-12-17 claude-qa, PR #487 (T-0210 slice 1 server: first page of an employee file, head ecec1734), fast lane APPROVE + merged:
  - q487-1 A reader with `time.attendance.read` but not `leave.request.read` sees `today.status = ON_LEAVE` (attendance's own day rule, as in the attendance report). Decide whether the first page should then say only "not at work".
  - q487-2 `today.leave` shows `leave_type_code` (e.g. `sick`) to any `leave.request.read` holder, as the Today absences board already does. Health data under PDPL: consider a narrower right for the sick type on both.
  - q487-3 Card AC: speed with 1,000 invented people is not measured; the page runs 7 transactions one after another.
  - q487-4 `missing` shows the IBAN gap to a reader of the file without a pay right (presence only, no value). Confirm that is wanted.
  - q487-5 A DONE/CANCELLED task from `tasks::open_about` turns the whole tasks part FAILED (`AppError::internal` in the API adapter); dropping such rows would be gentler. Not checked by qa: no cargo/DB run (low memory), CI ci-gate at ecec1734 is the proof.
- 2026-12-16 claude-db, PR #486 (T-0154 B2, 0049 blob 5fcd1ecd), signed off by reading:
  - d486-1 The request list over all statuses sorts by `created_at`, but only open requests have a company-wide index for it. `custody_assets.type_id` and `custody_assignments.request_id` have no index. Add them with the B3 migration.
  - d486-2 (done, same branch) The stage query looks for an open return request without `kind = 'RETURN'`, so it cannot use `custody_requests_one_return`. Add that condition (Rust only).
  - d486-3 Items returned as LOST before 0049 were put back as AVAILABLE and stay so after the upgrade. HR should review and retire them; worth a line in the release note.
  - d486-4 Enforced by the code only: asset moves other than out of RETIRED, one hand-over per item request, PENDING straight to COMPLETED, and the objection's reason and note after it is resolved.
  - d486-5 A receipt printed again reads the item's name, number and type as they are today. The accepted wording and the condition are frozen, those names are not. Consider a snapshot in B3.
  - d486-6 The new checks and FKs on the two existing tables scan under an exclusive lock. Use NOT VALID, then VALIDATE, once these tables are large.
- 2026-12-17 claude-security, PR #486 (T-0154 B2 custody server, head fdba07ec, 0049 blob 5fcd1ecd = signed), fast lane APPROVE + merged:
  - s486-1 (done, branch task/T-0154-own-handover) `acknowledge` / `dispute` / `read` / `lock_managed` lock the assignment row (FOR UPDATE) and answer 404 for an unknown id before the reach check, so a holder of the right in any scope tells "exists, not yours" (403) from "unknown" (404) and can hold a row lock on an item out of his reach. UUIDs are not guessable; check reach before the lock, answer 404 for both.
  - s486-2 (done, same branch: OWN_CUSTODY covers it) `assign` has no OWN_CUSTODY rule: an officer can hand an item to himself and then confirm it himself as the employee (via EMPLOYEE). Return/transfer/correct/cancel of it are then refused to him (good), but the hand-over has no second person. Decide whether `assign` takes the same rule.
  - s486-3 `clearance::outstanding_of` takes `today` from `Utc::now()` (not the module clock); only the derived stage uses it, the count of OPEN rows is unaffected. Pass the clock for tests.
  - s486-4 No test drives two sessions at once (two transfers, transfer vs return); that rests on reading (FOR UPDATE on the assignment, `require_open` after the lock, the one-OPEN-per-asset index), as claude-db noted.
  - s504-1 (#504) Employee-keyed custody routes (clearance JSON + PDF, list/request list `?employee_id=`) still go through `require_on_employee`: 404 unknown employee vs 403 out of scope, an in-tenant employee-existence hint; and the matrix `CUSTODY_HIDDEN` does not list return/transfer/correct/cancel/expected-return (covered by `lock_managed`, by reading only). Not checked: cargo/tests not run (low memory), CI ci-gate at 945ef773 is the proof; the merge conflicted only in the card; main had moved (T-0206, T-0208 #497: approvals/people/reports routes, permission_matrix REMIND_ONCE + cases) and auto-merged next to #504's CUSTODY_HIDDEN branch, read and independent but not compiled together — main CI is the proof.
  - s486-5 Not checked by security (low memory: no cargo, Docker, node or build): PDF content rendered, the web, the worker job run; CI ci-gate at fdba07ec is the proof. The merge onto origin/main 9c31d456 auto-merged `contracts/openapi.yaml`, `schema.d.ts` and `routes.rs` (main added T-0210 overview); main's schema names checked to appear once; main then moved to 30d53da9 (#485 T-0202), merged in too: routes/matrix/contract additions independent, names appear once, not compiled.
- 2026-12-17 claude-qa, PR #485 (T-0202 server: check before the pay month + state of the month, head aa604bba), fast lane APPROVE + merged:
  - q485-1 `check` needs only `payroll.run.read` but runs a full calculation and holds the run row (FOR UPDATE) and the installment rows meanwhile: a reader can delay send/calculate and load the DB; consider a rate limit or a short lock timeout.
  - q485-2 The "nothing stays" test counts runs, payslips and held installments, not audit_events / notifications / outbox; today `calculate_in` writes none, but a future audit or notice inside it would survive nothing only because of the rollback; add those counts.
  - q485-3 `state.waits_for` for role steps takes only holders with scope `ALL` (as `role_members`/notices do): approvers with a narrower scope are neither named nor counted.
  - q485-4 `waits_for` names RUN_MANAGE / RUN_LOCK / SHEET_CONFIRM holders and approvers to any `payroll.run.read` holder (name + code only); confirm that is wanted.
  - q485-5 Not checked by qa: no cargo/DB run (low memory), CI ci-gate at aa604bba is the proof; merge onto origin/main had one conflict (claude-backend notebook, both kept); auto-merged Rust (people/payroll.rs, approvals/requests.rs, routes.rs, permission_matrix.rs) and openapi.yaml / schema.d.ts read for clashes, none seen, not compiled. #480 (also runs.rs) still open: its merge must re-read `create`/`insert_run`.
  - d474-1 (T-0223, in review) Take-back publishes `record.state_changed` for `REQUEST`, which cancels tasks LINKED to the approval request but not those only sourced from it (`source_ref`, rule line without a record link): such open tasks stay open. Also cancel by `source_ref` for the take-back (a dedicated event or a flag).
  - d474-2 (T-0223, in review) The REQUEST record gets state `CANCELLED` while the approval itself stays APPROVED: a rule task waiting for proof state CANCELLED on a REQUEST would be closed PROVEN. Edge; name a distinct state or skip `prove` for REQUEST.
  - d474-3 (T-0223, in review) No test drives the engine from the LEAVE_REQUEST event itself (only REQUEST); the code path is shared (`cancel_source(None, Some(link))`), add one test.
- PR #480 review (T-0223, claude-qa 2026-12-17, APPROVE, merged):
  - q480-1 (closed by #522) Liveness: any audited change of the company outside `NO_INPUT` (people edits, attendance punches, settings) during the check forces a retry; a company with steady device punches can get `PAYROLL_BUSY` again and again. Narrow the count to the run's legal entity / month or to pay-relevant actions.
  - q480-2 (closed by #522) The 409 text "data it depends on" is broader than true: an address edit in `people` also triggers it. Word it as "the company's data changed" or narrow per q480-1.
  - q480-3 (closed by #522) `committed_by_others` counts the last day of `audit_events` of the tenant on every attempt (2x per attempt, up to 6): confirm an index on (tenant_id, occurred_at) and measure on a big tenant (joins q472-2).
  - q480-4 (closed by #522) `xmin <> pg_current_xact_id()::xid` misses own rows written inside a released SAVEPOINT (their xmin is the subxact id): such a row would count as "others" and every attempt would retry. None today (CI lock/review tests pass); document the rule or compare against `txid_current_if_assigned` + subxacts, or exclude own rows by a per-tx marker.
  - q480-5 Writers that reach pay without an audit row in the same transaction are not seen (card limit). Spot-checked attendance (reconcile runs in the fact's tx), leave, people contracts: audited. Not checked: imports, GOSI rates/settings, connector punch ingestion, every payroll/loans/discipline writer. A test that each pay-input writer writes an audit row would make the rule enforceable.
  - q480-6 (closed by #522) The refusal after three attempts has no test (card says so).
  - q480-7 Not checked by qa: no cargo/DB run (low memory); CI ci-gate at 0dc09671 is the proof. Merge onto origin/main auto-merged runs.rs (main added `insert_run`/`run_of_month`, disjoint from review/lock), payroll_db.rs, openapi.yaml, schema.d.ts; not compiled, main CI tests it. Conflicts: this file and the claude-backend notebook, both sides kept.
- PR #522 review (T-0223 follow-up, claude-qa 2026-12-17, fast lane APPROVE, merged):
  - q522-1 The trail window is one hour of `occurred_at` (the writer's transaction start): a writer transaction older than an hour that commits during the check is missed. `statement_timeout`/`idle_in_transaction_session_timeout` bound statements and idle gaps, not a whole transaction; set `transaction_timeout` (PG17) for app_user/app_worker below the window, or widen the window.
  - q522-2 `attendance/src/demo.rs` stores punches through `insert_many` without an audit row, so the last look never sees them (demo path only, as before #522); audit it or keep demo off real tenants.
  - q522-3 `trail::mark` loads every audit id of the tenant's last hour and sends them back as `id <> ALL($3)`; a tenant with many devices makes both reads large. Mark by max(id) of a v7 id plus the in-flight ids, or measure (joins q480-3/q472-2).
  - q522-4 Only the review (send) path is tested end to end with the new look; no DB test locks a run while a punch import of the run's month (first/last span) or of another month lands, and none for a night shift that ends in the next month.
  - q522-5 Not checked by qa: nothing compiled or run (low memory; no cargo/Docker); PR CI ci-gate green at b539b65a and main CI after the merge are the proof. The 33 listed actions were each traced to their writer (pending requests, documents, positions, work locations, display names, contacts, downloads/exports): none writes a table the calculation reads in a state it reads. Not traced: GOSI/registry connectors, browser-runner writers.
| q483-1 | #483 T-0206 | sender loses amounts on cancel | `cancel` withholds pay facts whenever `requester_may` is false, so a sender whose type forbids his own cancel but who cancels with `cancel_any` gets his own request back without amounts; no leak, only less shown | test `requester == me` before `withhold_pay` |
| q483-2 | #483 T-0206 | 5,000 refusal untested | `export_rows` refuses on `count > max` before reading (never cuts), but no test drives TOO_MANY_ROWS | a small-`max` test of `export_rows` |
| q483-3 | #483 T-0206 | reach read per subject | a reader without `has_all` loads every distinct `subject_ref` of the tenant and runs `covers` in Rust each list/page; fine now, slow for large tenants | cache per request or push the scope into SQL once `covers` has a SQL form |
| q483-4 | #483 T-0206 | not run by reviewer | no cargo/DB run (low memory); CI ci-gate green at c976be56 is the proof; merge onto main auto-merged openapi.yaml and schema.d.ts, main CI tests it; the second merge (with #484) rebuilt `involved` in `get` (main moved it into `sees_answers`) by hand, not compiled | — |
- 2026-12-17 claude-db, migrations of #484, #496, #499, #500, signed off by reading:
  - d484-1 The trigger lets the api move an unsent file to any record type; that the sender is the uploader is checked by the code only (`set_of_record`). Consider allowing only known types in the trigger.
  - d496-1 The company-wide list sorts by `work_date`, but the index starts with the employee. Add `(tenant_id, work_date DESC, id DESC)` when the table grows.
  - d496-2 `decided_at` and `approval_request_id` can still be updated after the decision; only the code prevents it.
  - d496-3 The next check on `time_sheet_days`: add it NOT VALID and VALIDATE it in a later migration file (both in one file would keep the lock anyway).
  - q484-1 `set_of_record` removes a returned request's dropped files without checking a legal hold (same as `remove_of_record`); bytes stay, but the file closes.
  - q484-2 Opening/removing an own unsent file needs no right at all after the submit right is taken away (by design: "stays his"); revisit when rights are revoked for misuse.
  - q484-3 `api::file_owners` builds a second `Approvals` instance next to the router's; keep their clock/directory in step or share one.
  - d500-1 The link is a code without a foreign key; the trigger checks it when it is set. Safe while names are never deleted: whoever adds a DELETE right must add the key.
- PRs #492 + #506 review (T-0210 slice 2 server + web, claude-qa 2026-12-17, APPROVE, merged):
  - q506-1 `TOO_MANY_ROWS` is reported on field `columns`; it is about the filters. Use a request-level detail (or `q`) so the web can say "narrow the filters".
  - q506-2 The export loads up to 10,001 summaries in memory and renders in the request; measure time/memory at 10,000 people (joins the 1,000-person speed point of the card).
  - q506-3 The info sheet names a position/manager/location filter from the first person found; with nobody found it stays empty. Read the name by id instead.
  - q506-4 Contract-end filters use the latest contract by `start_date`; a person without a contract or with an open-ended one is never found by a date range (by design?). Say it in the UI hint.
  - q506-5 Not checked by qa: no cargo, vitest, build or browser (low memory); CI ci-gate at ffee9883 is the proof. Payroll sum row after the ColumnPanel move checked by reading only (sums still use `view.columns`; `tableView.test.tsx` green in CI).
- PR #490 review (T-0206 slice 2 server, claude-qa 2026-12-17, APPROVE, merged):
  - q490-1 The daily scan does not lock the request and writes key `limit.<activation>` while a press writes the Saudi date; a press and the scan in the same moment can both send on one day. Lock the row in `before_limit` (or one key per day).
  - q490-2 `deciders` takes one delegate (`active_delegate` LIMIT 1) while `authority` accepts any covering delegation; with two delegations at once only one delegate is reminded (never a wrong person). Read all of them.
  - q490-3 Not checked by qa: no cargo/DB run (low memory); PR CI ci-gate green at 131cbc29 is the proof; merge onto origin/main 446d40a5 had no conflicts, main CI tests it. Two presses at once checked by reading only (FOR UPDATE, notices re-read after the lock); no test drives it.
- 2026-12-17 claude-db, migrations of #508 (0053) and #509 (0056), signed off by reading:
  - d508-1 `app_worker` may read, insert and update drafts, but the job only deletes. Narrow it when the worker's rights are revisited (with d445-1).
  - d508-2 The end date has no upper limit in the database; only the code sets 30 days. A check against `updated_at` would make the promise hold for every writer.
  - d508-3 A row without content (`payload_enc` NULL) is possible in the database, and one such row makes the whole list answer with an error. Skip it in the list, or refuse it at commit.
  - d509-1 The database does not enforce one RECORDED event per open row. Two would show the person twice and double his amount in the sums. A partial unique index on `place_id` for RECORDED closes it; add it with slice 2.
  - d509-2 The same key used in two different runs at the same moment is stored in both, because each waits for its own run only. No double payment; two saves share one key.
  - d509-3 The bank file reads who is paid without the lock. A payment recorded during the export can still be in the file. The person's own order of work covers this today; slice 4 (lists) should close it.
- 2026-12-17 claude-db, 0058 (T-0150 slice 2), signed off by reading; B1 of the record blocks the slice:
  - d58-1 Once an answer is stored, the release before cannot read the payments of that run (unknown state). The header's "works with the release before" holds only until the first answer. Say so in the release note.
  - d58-2 An employee cannot object once HR has recorded a sheet. The spec says so (move 5 starts at HANDED_OVER), but a wrongly recorded sheet then depends on HR alone. For claude-ux to confirm.
- 2026-12-17 claude-db, 0055 (PR #516, T-0203 slice 1), signed off by reading:
  - d516-2 Checked by the code only: the run is LOCKED, the stored difference equals the two sides, and a correction in a sent run is not cancelled. A small trigger for the first one is cheap.
- 2026-12-17 claude-qa, PR #507 + #512 (T-0154 W2, custody screens, web), APPROVE:
  - ~~q512-1~~ CLOSED by T-0227 (#532): `AssetPage` reads the item's assignment history even without `custody.assignment.read`; the server answers 403 (no leak), but load it only with the right. DONE (T-0227).
  - ~~q512-2~~ CLOSED by T-0227 (#532): `UndertakingCard` (TypesPage) loads the undertaking before it checks `custody.assignment.read`: a needless 403 call; check first. DONE (T-0227).
  - ~~q512-3~~ CLOSED by T-0227 (#532): `isMe` is false until "my employee" has loaded, so on a slow line the officer sees return/transfer buttons on his own item for a moment (the server refuses OWN_CUSTODY); hide the buttons until it is known. DONE (T-0227).
  - q512-4 Not checked by qa: no vitest/tsc run (low memory, no node_modules here); PR CI node/e2e/contract green at 5b14ff03 is the proof; not tried on a real phone; the text "reminder 7 days and 1 day before" (expected.hint) not traced to the server job.
- PR #488 + #497 (T-0208 slices 2 and 3 server, claude-qa 2026-12-17, fast lane APPROVE):
  - q497-1 "Paper after N days" looks at one request: two back-to-back sick requests of N days each pass without a paper (recorded as open for the Owner in the card); decide whether adjoining requests of one type add up.
  - q497-2 An HR officer with `leave.paper.open` on himself may remove the paper of his OWN leave (leave `paper::authorize` has no own-record refusal, unlike loans and people papers); refuse Remove when `own`. **Server done in T-0230.**
  - q497-3 People papers (move/raise) open for any holder of `people.employee.read` without a scope check (`caller.require`, as the rest of the employee file today); when scoped people roles come, use the employee-in-scope check here too.
  - q497-4 Not checked by qa: nothing compiled or run locally (low memory, no cargo/Docker/node); PR CI 18/18 green at aff39c5c and the merged tree (auto-merged openapi/schema.d.ts/permission_matrix) is proven only by main CI; all `LeaveRequestInput` literals in the merged tree carry `paper_file_ids` (grep).
- 2026-12-17 claude-security, PR #499 (T-0206 slice 3, hand-over / decide in place) at 6e7b294a, APPROVE:
  - s499-1 The person who hands a step over is not counted by DECIDES_TWICE: an act_for holder can hand step 1 to a person he picks and decide step 2 in place; consider counting HANDED_OVER actors in the two-steps rule.
  - s499-2 Print: a decision with reason `in_place` and no named approver (empty role) reads only "Approved"; add words for `in_place`.
  - s499-3 Empty-role step taken over: nobody is told; consider telling HR or the requester.
  - s499-4 The assigned approver's active delegate is not told when the step is taken over.
  - s499-5 `hand_over` loads every TYPE_READ holder to test one membership (CANNOT_DECIDE); use a targeted query.
  - s499-6 PreparersGuard is asked only for stand-ins: a preparer who is the path's own approver of a payroll run is not refused (pre-existing); decide on four-eyes for ordinary approval.
  - s499-7 Not checked by security: no cargo/DB test run (low memory); rust CI failed log not readable from here (said to be the gapless migration number only).
- 2026-12-17 claude-qa, PRs #500 + #503 (T-0170 server: joining two names, legal basis, limit hints) @ 1c4f17e5, APPROVE (not merged: goes with integration/0051-0054):
  - q503-1 `name_join::follow` writes one audit row on the run with a count only; add the old and new code (and entry ids) so the trail says which entries took which name.
  - q503-2 The `check` fingerprint covers codes, names and per-run counts but not the `into` name's legal basis or `from`'s `stopped_at`; harmless today (the basis is not taken over), add them if the preview ever shows them.
  - q503-3 A repeat join (`from.joined_into == into`) answers 200 before `pair` and without comparing `check`: fine as idempotence, document that a stale `check` is then accepted.
  - q503-4 `join` row-locks every open run of the company (`lock_open_runs`) for the whole join: on a large tenant calculations wait; consider locking only the runs that carry `from`.
  - q503-5 Limit hints read the last calculation's payslip: after an entry changes in a CALCULATED run the hint uses the old wage due until it is calculated again; say so in the hint text.
  - q503-6 Damage limit = full monthly wage / 6 (`facts.employment.monthly_wage`); claude-research to confirm whether Art. 91's "wage" is basic or total (R-DD-03).
  - q503-7 Not checked by qa: no cargo/Docker run here (low memory); proof = CI run 49918090595 on scratch SHA d26e4a2b (= head + `--no-fail-fast` in ci.yml only): every test green except the two gapless-migration tests (0055 after 0049, expected until the integration branch); the PR's own rust job stops at that test. The web side (task/T-0170-web-join) is not part of this review.
- 2026-12-17 claude-db, 0059 (PR #519, T-0226), signed off by reading (d516-1, 3, 4, 5 were fixed in #516):
  - d519-1 `ask_later_runs` locks later runs by month; corrections and entry names lock them by id. Two such actions at once can deadlock, and one fails and must be repeated. Order by id here too.
  - d519-2 A later run that is being calculated for the first time at that moment has no payslips yet, so it is not marked for a new calculation. The check at sending still refuses it.
  - d519-3 The trigger looks for the approval request without an index on `entity_ref`. Fine today: one lookup per deletion.
- 2026-12-17 claude-security, PR #509 + task/T-0150-s2-receipt (T-0150 slices 1+2 server, head e167362a, 0056 + 0058), fast lane APPROVE both, not merged:
  - s509-1 Undo + record again (same transfer, same day) moves a "says not received" row to "paid, awaiting answer": the tile clears; only the sheet date (`denied_at`) and the history remember his denial. Spec allows it (asked again), but show "denied an earlier payment" on the row so the tile cannot be cleared quietly.
  - s509-2 SHEET_BEFORE_DENIAL / SHEET_BEFORE_PAYMENT are Rust-only (the trigger cannot see `received_on`, the event is written after the row). Safe under the run row lock; a deferred constraint trigger on the event could add the second layer.
  - s509-3 0056/0058 grant INSERT/UPDATE on places and events to `app_worker`, which only reads them (reminder scan). Least privilege: `app_user` only.
  - s509-4 The employee's "not received" note and answer times are shown to every holder of `payroll.run.read`, not only to recorders (spec: "HR reads it"). Same audience already sees every net pay; consider the note for PAYMENT_RECORD only.
  - s509-5 The bank file reads who is paid without the run row lock: a file made while a record commits may still hold that person. Export only, no money moved; take the lock (FOR SHARE) for a stable file.
  - s509-6 Not checked: nothing compiled or run (no cargo/Docker); PR #509 CI pending at review, slice 2 has no PR and its `rust` run was not seen; "red only for the gapless number" not verified; web #518 not reviewed; 0058 hash fb96afa49cdc94ae not reproduced (blob 6ff63b75, SHA-256 6533d066).
- PR #510 + #515 (T-0208 web, slices 1 to 3, claude-qa 2026-12-17, fast lane APPROVE):
  - q515-1 (web part CLOSED by T-0227 #532, rest open) `LeavePaperCell` offers HR (`leave.paper.open`) "remove" also on his OWN leave's paper (web mirror of q497-2); hide removal when `own`, together with the server fix. Web DONE (T-0227); the server part stays with q497-2. **Server done in T-0230.**
  - q515-2 `LeaveApprovalDetails` asks "my employee" (`useMyEmployee`) on every approval page only to decide the own-paper button; share the one answer of the session instead of a call per page.
  - q515-3 Not checked by qa: no vitest/tsc/eslint run (low memory, no node_modules); PR CI node/e2e/contract green at 202e518a is the proof; the merge with main had a code conflict in `web/src/mocks/mockApiClient.ts` (kept papers links + custody `withRequests`), proven only by main CI; not tried on a real phone camera or the real scanner.
- PR #513 (T-0226 web faults of demo walk 8, contains records/qa-walk8, claude-qa 2026-12-17, fast lane APPROVE):
  - q513-1 `ATTENDANCE_NOT_PRICED` is set per payslip (runs.rs: attendance counted but nothing deducted) and can mean pay too high, yet it stays among the general warnings (still counted, not hidden); decide with claude-ux whether it joins `MONEY_WARNINGS` or is said once for the run as the card states.
  - q513-2 `componentCode` folds less than the server's `match_key` (Arabic-Indic and Persian digits, ٱ, ی, ک are not folded) and keeps the article: "بدل اتصال ٢"/"2" and "بدل سكن"/"بدل السكن" get two codes, so two columns (no wrong amount); gone once the server gives the code (card, server item 1). **Needs the server** (T-0227): since #517 the server gives the code, but its key keeps the article (q517-1), and no call gives the web the names the company uses, so "بدل السكن" cannot be offered for "بدل سكن". **Server done in T-0230.**
  - q513-3 Not checked by qa: no vitest/tsc/eslint run (low memory, no node_modules); PR CI node/e2e/contract green at b44cd3ab is the proof; componentCode copied and run in plain node (stable, matches `^[A-Z][A-Z0-9_]{0,30}$`, 0 collisions in 200,000 names); not looked at in a browser, English texts not read.
- T-0149 part 3, own open points (claude-backend, 2026-12-17):
  - b149-1 Somebody who moved between legal entities in a month: his late allowance counts once (the larger one) in the run, but a later difference is priced with the days of one sheet only, so up to one allowance can be off. Price both sheets together.
  - b149-2 The short minutes of a week stand on its last day, and one day never costs more than its wage (spec §8), so a week short by more than a day costs one day. Needs the week on the stored day.
  - b149-3 `GET …/runs/{id}/attendance` and the 409 MAY_PAY_TWICE read every payslip of the run; page or filter in SQL for very large runs.
  - b149-4 A difference that takes money away is never cut at half the wage, like an entry by hand (warning only). Carrying it needs a stored remainder.
  - b149-5 q410-6 stays open: no payroll test with a late rounding step above 0.
- PR #516 (T-0203 slice 1 server, correction of a locked payslip, claude-qa 2026-12-17, fast lane APPROVE @ 12ddd3a9):
  - q516-1 A second correction from DATA does not put the days typed in the first (kept via `by_hand`) back into `EmployeeMonth`: the kept ABSENCE line stays, but `WORK_DAYS_DEDUCTED` capping against absence/leave days then uses today's days, so the two can overlap; apply earlier typed days in `apply_to_month` too.
  - q516-2 `consent_on` has only an upper bound (not in the future); a date before the corrected month or before the payslip is accepted; require it on or after the run's lock.
  - q516-3 A correction already partly paid by a locked run cannot be taken back; fixing it needs a second correction that both pays the rest of the first and takes back (two lines in one run). Consider netting the corrections of one payslip in one line, or say it on the screen.
  - q516-4 A correction can be taken by a later month's open run calculated before the nearer one (December before November): paid exactly once, but in the later month; prefer the oldest open month or warn.
  - q516-5 `open()` is capped at 1000 rows with no paging or "more" flag: a company with more open corrections silently misses some in the list.
  - q516-6 List, open list and paper need only `payroll.run.read` and show the free-text reason: confirm with claude-security that every holder of run.read may read it (no PDPL leak via managers with read).
  - q516-7 A positive correction does not widen the Art. 93 room for a negative one in the same run (spec: no wage of that month); confirm with counsel together with the R-DD-01 consent question.
  - q516-8 Not checked by qa: no cargo/Docker/build run (low memory); proof is scratch CI 49930882817 (rust green, node red only for the i18n names that 12ddd3a9 adds); PR CI 49937142073 at the head was still queued; DB tests 3–9 and the unit-test bodies read by name only; paper not opened; WPS file with a correction line and #519 code not looked at.
- PR #519 (T-0226 point 2, delete a never-sent payroll run, 0059; deletion part only, claude-qa 2026-12-17, fast lane APPROVE @ be22992c):
  - q519-1 Later runs are only `period_start > month`: a run of the SAME month in another legal entity holding the same person (moved mid-month) is not marked for recalculation.
  - q519-2 The preview is a GET that takes `FOR UPDATE` on every open run of the tenant; a read briefly blocks calculations and entry changes — lighter lock or NOWAIT for the preview.
  - q519-3 Deleting locks every open run of the tenant (serialises with all entry-name changes and calculations); watch with many entities.
  - q519-4 Tests do not assert the money totals or `legal_entity_id` in the audit row, nor a deleted run that held a refund.
  - q519-5 Not checked by qa: no cargo/Docker run (low memory); PR CI at be22992c pending when read; the #517 part not reviewed.
- PR #502 (T-0206 web: all requests, remind, print, claude-qa 2026-12-17, fast lane APPROVE):
  - ~~q502-1~~ CLOSED by T-0227 (#532): The search `q` (a typed name or employee number) is kept in the address of `/all-requests`, so it stays in browser history; it is a filter the reader typed (allowed), but consider keeping only state/type/dates in the address. DONE (T-0227): the search stays in memory.
  - q502-2 On the request page the remind button gets `who={assignee ?? ''}`: when the step has no named person its accessible name reads "Remind  about #…" with an empty name; pass the role name or the generic "whom it waits for".
  - q502-3 Not checked by qa: no vitest/tsc/eslint run (low memory, no node_modules); PR CI node/e2e/contract green at f6beaca2 (allRequests.test 17, myPermissions.test 7, notifications.test 30) is the proof; not looked at in a browser, the PDF not opened.
- PR #517 (T-0226 server: allowance code from the name, overtime hours, claude-qa 2026-12-17, fast lane APPROVE):
  - q517-1 `match_key` keeps the article, so "بدل الهاتف" and "بدل هاتف" get two codes (only TRANSPORT is special-cased); consider an article-insensitive key for the code lookup. **Server done in T-0230.**
  - q517-2 A code typed by hand is not compared with the company's names: it can give one name a second code, or take a `PAY_…` code the server made for another name.
  - q517-3 Without `name_en` the English name comes from the oldest row of that name (ORDER BY min(created_at)); a later English rename is not used.
  - q517-4 Not checked by qa: no cargo/Docker run (low memory); PR CI rust/isolation/contract green at 6425c710 is the proof. A date cell of 1900-01-01..14 in the hours column would be read as a time.
- PR #521 (integration 0051 to 0054: #496, #499, #508, #500, #503; claude-qa 2026-12-17, fast lane APPROVE, merged onto 93b76a7e):
  - q521-1 The new audit actions of 0051-0054 (short absence submit/withdraw, employee drafts, name join, legal basis) are not in `payroll/src/inputs.rs` `NO_INPUT_ACTIONS`, so main's `pay_moved_since` counts them as pay changes: safe (a second look, never a wrong payslip), but a draft being typed while a run is sent or locked can end in PAYROLL_BUSY; add the ones payroll never reads.
  - q521-2 The printed short absence names its day "Day to correct" in the integration head; main's `request_words::label` (#522) already gives "يوم الاستئذان / Day of the absence" for `short_absence`, kept in the merge.
  - q521-3 Joining entry names does not count as preparing a run (PreparersGuard); known, by the card.
  - q521-4 Not checked by qa: no cargo/Docker/node run (low memory); PR CI green at 72b32e5e; the merge onto 93b76a7e had code conflicts in `payroll/src/payslips.rs` (main's `previous_run_id` kept, the integration's `mut` for joined names), `api/tests/permission_matrix.rs` (`added[0].id` + `runs[0].0/.1`), `payroll/src/lib.rs` doc and `openapi.yaml` (`legal_warnings` under RunEntryList; patch-id equal to main's own change); `schema.d.ts` auto-merged (same lines, shifted hunk); all proven only by main CI.
- PR #523 (T-0206 web slice 3: the approver is away, hand over / decide in place; claude-qa 2026-12-17, fast lane APPROVE, merged):
  - q523-1 (web part CLOSED by T-0227 #532, rest open) The hand-over person list leaves out self, the assigned approver, the requester, inactive and role-less users, but not the request's subject, the sole holder of a role step (SAME_PERSON), users whose roles lack approvals read (CANNOT_DECIDE), earlier approvers (DECIDES_TWICE) or the sole decider of a later step; the server refuses each with a sentence under the field. Filter at least the subject (`subject_membership_id`) if the detail carries it. Subject DONE (T-0227). The other cases the detail does not carry; the server keeps refusing them with a sentence.
  - ~~q523-2~~ CLOSED by T-0227 (#532): `NOT_ALLOWED` (member, 409: a type that needs a stand-in guard has none) has no sentence: the away dialogs show the general failure and DecisionDialog shows "changed meanwhile" with a reload; add `away.refused.NOT_ALLOWED` and map it in `refusalOf`. DONE (T-0227).
  - q523-3 Not checked by qa: no vitest/tsc/eslint run (low memory, no node_modules); PR CI node at 6a6f2385 ran awayApprover.test 17 + notifications.test 31 (110 files) green, e2e/contract green.
- PR #526 (T-0210 slice 3 web; claude-qa 2026-12-17, fast lane APPROVE at badbb421, merged):
  - ~~q526-1~~ CLOSED by T-0227 (#532): `useLeaveGuard` holds app links and tab close, but not the browser's Back button (popstate): unsaved typing on a draft step is lost silently; hold it (push a guard entry, or the router's own blocker) and test it. DONE (T-0227).
  - ~~q526-2~~ CLOSED by T-0227 (#532): No web test presses "finish" twice; one person is safe today only by the disabled button and the server's version check (#508); add a test that a second click/a second POST makes no second person. DONE (T-0227).
  - q526-3 The shared `ManagerSelect` (>200 people → search box) is tested through the list filter only; add one form/draft test with `has_more` that finds a manager by search.
  - q526-4 `SummaryDialog` sends `chosen` filtered by order only, not by `closed(part)`; harmless today (closed boxes are disabled and not in the first choice, server checks the right), but filter closed parts out too if the first choice ever grows.
  - q526-5 Not checked by qa: no node/vitest/browser run here (no node_modules, low memory); proof = PR CI run 49941622199 (node, e2e, contract green) on head badbb421; the real server with the web, and the printed paper by eye, not tried.
- PR #511 (T-0170 web part 3: join two names, legal basis, hints in an open run; claude-qa 2026-12-17, fast lane APPROVE at f7eff1a3, merged):
  - q511-1 `LegalHint` prints `formatSar(hint.amount ?? 0)` / `limit ?? 0`: a limit gap that arrives with a null amount or limit would read "0 ر.س"; leave the sum out (or the hint) when it is null.
  - q511-2 No web test types into an open dialog/field, changes an entry and checks that the quiet reread of entries + hints (`showEntries` → `refreshEntries`) keeps the typed text; the AC rests on reading only.
  - q511-3 `JoinNamesDialog` fakes `{ data: null, response: new Response() }` while nothing is chosen; a small `useApiLoad` "idle" state would be plainer.
  - q511-4 Not checked by qa: no vitest/tsc/browser run (low memory, no node_modules); proof = PR CI on f7eff1a3 (node, e2e, contract, ci-gate green); the real server with this web not tried.
- PR #524 (T-0207 web slice 1: short absence; claude-qa 2026-12-17, fast lane APPROVE at b64d4425, merged):
  - q524-1 `short.detail.over` ends «الشركة تنبّه ولا تمنع، والقرار لك»: shown to every reader (the requester too) and after the decision, and wrong if the company has switched to STOP since; show "والقرار لك" only with `can_decide` while IN_APPROVAL.
  - q524-2 `ShortAbsenceDialog.submit` awaits a day preview (when the day was not read yet) before `setSaving(true)`: a second press sends a second POST; the server's lock + OVERLAPS refuses it, but the user then sees "overlaps" after a send that worked. Set saving first.
  - q524-3 WARN over the limit is shown only once the hours preview for the current hours has answered (300 ms settle + request); a quick send goes without seeing it (server accepts under WARN). Hold the send until `answer` is current, or say "checking".
  - q524-4 Not checked by qa: no vitest/tsc/browser run (low memory, no node_modules); proof = PR CI on b64d4425; the real server with this web not tried.
- PR #520 (T-0206 server: giving a step away counts like deciding it; claude-security 2026-12-17, fast lane APPROVE at 3c5623fb, merged):
  - q520-1 Authority used through a delegate is not counted as the principal's own: a delegate approves step 1 on A's behalf (actor = delegate, `on_behalf_of` = A); A (with act_for) may then give away or decide step 2 in place, and step 2 may be given to A. Count `on_behalf_of` rows of the round in `may_take_step` like `check_ordinary_approval` now does.
  - q520-2 An ordinary approval by a payroll preparer is asked of PreparersGuard only when a step of the round was taken over (`check_ordinary_approval`); #528 extends the guard.
  - q520-3 Not checked by security: nothing compiled or run (low memory); proof = PR CI ci-gate green at 3c5623fb and main CI after the merge.
- PR #530 (T-0154 B3 custody damage, payroll line CUSTODY_DAMAGE; claude-security 2026-12-17, BLOCK at 03865ec3 on s530-B1, the rest here):
  - s530-1 (done, #530) `objections::check_answer` lets REDUCED/ACCEPTED go below `deducted_total + held_amount`; the CHECK `custody_damage_cases_held` then fails as a 500. Return 409 `amount` BELOW_DEDUCTED (after B1 it should be unreachable, keep the guard).
  - s530-2 The Art. 91 cap and the half-wage budget are per run, not per calendar month: two runs covering one employee in one month each get five days (same pattern as penalties, T-0124).
  - s530-3 No run warning for charges carried over the Art. 91 cap (penalties have PENALTIES_OVER_MONTHLY_CAP); add DAMAGE_OVER_MONTHLY_CAP.
  - s530-4 A leaver's PAYROLL charge is not offered to the end-of-service settlement; it stays CHARGED and blocks the clearance until HR waives or records a payment. Feed `remaining` into the settlement (with the Art. 91 / final-pay rules) or state the manual step in the UI.
  - s530-5 A charge held by a run that is never locked (abandoned, not deleted) stays held and no other run takes it; release holds of runs older than N months or show them.
  - s530-6 `record_payment` is allowed while the objection window is open; the case closes RECOVERED and the employee loses his objection (`may_object` false). Refuse before the deadline unless he withdrew/no objection is possible, or keep `may_object`.
  - s530-7 Cap = five days of BASIC (`monthly_penalty_cap(basic)`); claude-research to confirm Art. 91 "wage" (basic vs actual wage); basic is the protective reading.
  - s530-8 `deduct_month <= run.from` with a cycle not starting on the 1st delays the first deduction by one run (conservative, not wrong).
  - s530-9 (done, migration 0062 PR) `to_case`: an unknown `recovery` value decodes silently as PAYROLL; decode error like status/cause.
  - s530-10 (done, #530) Join with #528: deleting a run must release `custody_damage_cases.payroll_run_id/held_amount` first (FK `custody_damage_cases_run_fk` otherwise refuses the delete); a correction/reversal of a locked run must not refund CUSTODY_DAMAGE (trigger forbids `deducted_total` going down) or needs its own path; payments of a run: no custody effect.
  - s530-11 Join with #525: `runs.rs::calculate_up_to` (custody hold after penalties, budget from `calculate(month)` incl. attendance) and `inputs.rs::reasons` (CUSTODY_DAMAGE_CHANGED next to the attendance reasons) will conflict textually; keep the order loans → penalties → custody.
  - s530-12 (done, #530) Migration lands as 0059: rename file, header, `backend/migrations/AREA.md`, and "migrations 0022, 0049 and 0057" in `custody/src/lib.rs`.
  - s530-13 Not checked by security: nothing compiled or run (low memory, no cargo/Docker); `rust` CI pending at review time (gapless-number failure expected); web part, OpenAPI/schema.d.ts and the isolation registry rows read by sampling only.
- PR #528 (integration 0055-0058: #516 corrections, #509 + s2 payments/receipts, #519 delete a run; claude-security 2026-12-17, fast lane APPROVE at 7f150761, merged with main incl. #520):
  - q528-1 Deleting a run that held a correction marks only LATER open runs; an open run of an EARLIER month that could now take the freed part is not marked `needs_recalculation` (sending refuses it, so no double pay; the employee waits for a recalculation).
  - q528-2 `makers_of_run` counts who made a correction, not who cancelled one: somebody who cancelled a correction the run paid (changing its amounts) may still approve it in somebody's place.
  - q528-3 `makers_of_run` also counts makers of corrections cancelled after the run was calculated (their lines stay until recalculation): stricter than needed, no money effect.
  - q528-4 Integration test for correction + deletion + payment + receipt in one sequence is missing (each pair is tested; payments read only locked net, deletion only never-sent runs, so the paths do not meet).
  - q528-5 Not checked by security: nothing compiled or run (low memory); merge resolution touched only records and the generated client (description text of NotificationKind, both sides kept). Proof = PR CI ci-gate green at 7f150761 and main CI after the merge.
- PR #532 (T-0227 web leftovers; claude-qa 2026-12-17, fast lane APPROVE at b4407c72, merged):
  - q532-1 `refusalOf` maps `caller` only for DECIDES_TWICE/LATER_STEP/PREPARED_THE_RUN. The server's `may_take_step(.., CALLER)` can also answer `caller` OWN_REQUEST, and `caller` NOT_ALLOWED (rewritten from `member` in `ask_module`). On a hand-over of a type without a stand-in guard, NOT_ALLOWED comes first, so the hand-over dialog shows the general failure. Map both (claude-web).
  - q532-2 `fixOf` hides the request button without `approvals.request.read`, but the server also lets the requester and the deciders open the request (`sees_answers`). A payroll reader who decides that request loses the direct link (his inbox still has it). Accept, or offer the link when the month check says he decides it (claude-web).
  - q532-3 `useLeaveGuard`, two loose ends. (a) After "leave" by `history.go(-2)` to a page outside the app, `beforeunload` still sees `dirty`, so the browser asks a second time. (b) When the form unmounts while held without `goTo` (session end), its twin entry stays: one extra Back. Clear `dirty` in `leave` (claude-web).
  - q532-4 Not checked by qa: no vitest/tsc/eslint/browser run (no node_modules, low memory). Proof = PR CI run 49954101558 (node, e2e, contract, ci-gate green) on b4407c72. English read by eye for approvals only.
- PR #525 (T-0149 part 3, payroll reads the confirmed sheet; claude-qa 2026-12-17, fast lane APPROVE at d4b0a22c, not merged: goes with the integration branch):
  - ~~q525-1~~ CLOSED in #529 head d53b01fb (`leave_as_confirmed` re-adds the sheet share at confirmation; `sick_shares` before side at `confirmed_at`; security checked): `payroll/src/attendance_month.rs:649` `leave_as_confirmed` gives back an unpaid leave taken back after the confirmation (+1 day) but not a sick leave below full pay: the run then pays that day in full where the sheet had 75 %/0 %. Right in total when HR adds the difference; if HR ignores it the employee keeps the unpaid share. Re-add the share as the sheet had it (keep the share on the sheet day, or read it from the CANCELLED request); `attendance_difference::sick_shares` has the same blind spot on its `before` side.
  - q525-2 `attendance/src/sheet/pay.rs` `corrected_month` prices a difference on top of earlier ADDED ones that may not be paid yet; the sum stays right only while those stay ADDED. Refuse undoing an ADDED difference once a later one of the same person and month is held by a payslip (or price it again).
  - q525-3 Days taken off by hand beside a difference that takes a day only warn (DEDUCTED_DAYS_MAY_REPEAT, P4): the same day can be deducted twice; consider it for MAY_PAY_TWICE.
  - q525-4 Moved in the month: `late_rule` ORs the two sheets' `by_minute` and keeps the larger allowance once (`attendance_month.rs:243`); state it in spec 15 §8.
  - q525-5 Own sheet confirmed without effect + other sheet with days: NO_ATTENDANCE_RECORDED is shown although the other sheet's days count (`attendance_month.rs:363`).
  - q525-6 `attendance_difference::rates_of` takes the oldest payslip that used the version (`ORDER BY r.created_at`); prefer the LOCKED run's payslip.
  - q525-7 Two runs of one entity (e.g. Dec and Jan) calculated at the same moment can both take a difference whose salary month was locked without it; the send/lock re-check (`held_elsewhere`) catches it and it converges, at the cost of a 409 round. A lock per difference or per entity would avoid it.
  - q525-8 Not checked by qa: no cargo/Docker/node here (low memory); PR `rust` red only at the gapless migration test; scratch run 49942380615 on 29e4909f (= head + ci.yml only) still queued at review time, result not seen; DB tests read by name only; web 4b not part.
- PR #529 (T-0149 part 4b web: payroll uses the confirmed sheet; claude-qa 2026-12-17, fast lane APPROVE at 73112631, not merged — goes to main with #525/#527):
  - ~~q529-1~~ CLOSED in #529 head d53b01fb (security checked): `runAttendance.state.NONE`/`LIVE` and `source.meaning.NONE` say attendance changes no pay, but `attendance_difference::due` still adds earlier-month differences under every source; add "except differences of earlier confirmed months" (the block lists them below).
  - ~~q529-2~~ CLOSED in #529 head d53b01fb (security checked): Send refused `ATTENDANCE_NOT_CONFIRMED` while `/attendance` cannot be read (or before its refresh answers): `waitsForSheet` needs `known.state === 'OPEN'`, so no refusal box shows; fall back to `SheetNotConfirmed` without links when the state is unknown.
  - ~~q529-3~~ CLOSED in #529 head d53b01fb (security checked): `accept_repeats=true` skips the whole MAY_PAY_TWICE check on the server: a recalculation by someone else between the refusal and "both are right" can add people HR never saw; bind it to the run's `calculated_at` (or the named codes) and refuse on mismatch.
  - ~~q529-4~~ CLOSED in #529 head d53b01fb (security checked): Stale code comment `web/src/modules/time/sheet/SheetPage.tsx:99` "Payroll does not read the sheet yet".
  - ~~q529-5~~ CLOSED in #529 head d53b01fb (security checked): `time.json` `LATER_DIFFERENCE` / `detail.effect` (from #524) say a confirmed month's salary does not change on approval: true only for CONFIRMED_SHEET; under LIVE a run not yet calculated takes it. Make it depend on the source.
  - s529-1 `sheet/value.rs` `Effect::against` + `differences.rs` `Stored::against`: when the leave code is the same before and after, `lost` stays (0, 0), so a sick day whose tier dropped (an earlier sick leave approved later) is not "against the employee" and RECOVERY_OFF does not stop adding it; the amount itself is priced right by `attendance_difference::due`. Ask `lost_share` whenever a leave is on the day.
  - s529-2 LIVE / NONE texts (`source.meaning.*`, `runAttendance.state.*`) say recorded differences of earlier months still enter; `due` pays one only when a payslip used that sheet version (`rates_of` None → `not_paid`). Say "of months paid from a confirmed sheet".
  - s529-3 q525-1 fix keeps the sheet share of a sick day taken back after the confirmation, while the other sick days of the month are tiered by the leave module as it is now (without that day): a day near a tier edge can be counted once at the old tier (sheet) and the next day at the new one. Difference HR settles makes it right; check with a 30/31-day edge test.
  - s529-4 Not checked by security: nothing compiled or run (low memory); merge onto main read by hunk (main brought only T-0227 web: PayrollRunPage, monthModel, payrollModel, settings files auto-merged, read whole); PR CI on d53b01fb all green incl. rust (run 49954995699); main CI runs on the push.
  - q529-6 Not checked by qa: no vitest/tsc/cargo/browser run (low memory); proof = PR CI on 73112631 (node, e2e, contract, isolation green; `rust` still running, not seen).
- 2026-12-17 claude-qa (PR #518 T-0150 slice 1 web, APPROVE, merged):
  - q518-1 `summary.not_received` is never shown: tiles show due + paid only, so with a denial due + paid ≠ to pay, and the "paid" tile is smaller than the "paid" tab (its rows include NOT_RECEIVED) → a third figure "said nothing arrived" (claude-web).
  - q518-2 list of runs (`RunPaymentState`): PARTLY with due 0 and only denials reads "0 left · 0.00" → name the denials there (claude-web).
  - q518-3 refusal codes NOT_IN_RUN, DUPLICATE, RECEIVED_BY_EMPLOYEE, RECEIPT_RECORDED, ALREADY_RECEIVED fall to the generic "changed, now <status>" sentence → own sentences (claude-web).
  - q518-4 Not checked by qa: no vitest/tsc/browser run (low memory); proof = PR CI green on 0f2d4d7e; the merge onto 9ef30cb8 (3 code hunks with #529) only by reading — main CI proves it.
  - q533-1 Delete a run: the web compares a second preview just before DELETE, but the server deletes without an expected version, so an entry added in the gap is deleted unseen → let DELETE take the preview's figures (or a version) and refuse on a change (claude-backend + claude-web).
  - q533-2 `payrollTypes.ts`: the EntryLegalWarning doc comment now sits above `PayrollRunDeletion` (two stacked comments) → move it back (claude-web).
  - q533-3 When someone else deleted the run while the dialog was open (preview NOT_FOUND), the list says "حُذف مسير …" as if this user did it → a "deleted already" notice (claude-web).
  - q533-4 Not checked by qa: no vitest/tsc/browser run (low memory, no node_modules); proof = PR CI node + e2e green on 0ca771ba; origin/main was the PR's base, so the merge tree = the tested tree.
  - q533-5 #530 (merged in the same hour) added `custody_charges` to `PayrollRunDeletion`; the web's `FREE_AGAIN` list does not show it, so custody charges that become free are not named in the delete preview → add the key + texts (claude-web).
- PR #536 (T-0230 server: faults of demo walk 9; claude-security 2026-12-17, fast lane APPROVE at 9e3b5b00, merged):
  - s536-1 `components::code_for` now hashes `allowance_key` (no article) instead of `match_key`: an allowance whose rows were ALL deleted and is added again gets a different `PAY_…` code than before T-0230 (old runs keep the old code, so a year report shows two columns). No money effect; accept or try the old key first when no row is left.
  - s536-2 `allowance_key` strips any leading «ال» of a word with ≥3 letters left; after `fold_letter` (إ/أ→ا) a word like «إلزامي» becomes «زامي». No two real allowance names found that collide; add a test list of common allowance names.
  - s536-3 The task brief goes to every member of the task's pool role (`pool_member`), also while the task is assigned to one of them; "only the doer" would be `assignee || (pool_member && assignee is none)`.
  - s536-4 Asking notices end only in `notices::waiting`/`decided` and the daily scan of ENDED requests; a step given away without a new activation (if any path does that) keeps the old notice until the request ends.
  - s536-5 Not checked by security: nothing compiled or run (low memory); proof = PR CI ci-gate green at 9e3b5b00 and main CI after the merge (clean, no conflicts). Contract vs client read by diff only.
- 2026-12-17 claude-db, custody damage (PR #530, SQL hash c602b1a4), signed off by reading:
  - d530-1 (waiver against lock: done in #530 0fd0c222; two runs calculated together: still open) No test lets two sessions work at once: waiver against lock, and two runs calculated together.
  - ~~d530-2~~ (done in #530 0fd0c222 = s530-B1, checked by security) A run of the next month that is locked before the last day to object would deduct inside the 15 days. Refuse it at the lock, or check the date.
  - d530-3 Checked by the code only: the item was returned, the employee is that of the assignment, and `due_amount` goes down only with an answered objection.
  - d530-4 The case does not say which run took how much; several charges are one line on the payslip. A correction or a question later needs that. Consider a small insert-only table.
- PR #530 re-review (claude-security 2026-12-17, APPROVE at 0fd0c222, merged; s530-B1 closed):
  - s530-14 (done, migration 0062 PR) Midnight race: `objections::file` takes `today` before the row lock; a run calculated just after midnight of the next day can hold the charge first, then the objection (judged on the old day) is filed on a held charge; if that run locks and the objection is accepted, `answer` gives 409 BELOW_DEDUCTED and HR must pay back by hand. Re-read `today` after the lock, or refuse filing while `payroll_run_id` is set.
  - s530-15 Not checked by security: nothing compiled or run (low memory); proof = PR ci-gate green at 0fd0c222 and main CI after the merge (main had moved by #518 web/i18n only).
- PR #537 (claude-qa 2026-12-17, APPROVE fast lane at d0d90d17, merged; T-0203 web slice 1):
  - q537-1 After a lost answer `arrived()` takes any new correction with the same reason text as "saved"; a second tab with the same reason would be misread. Compare the draft or check too.
  - q537-2 The "correct" and close buttons show on the manager's own payslip; the server refuses (OWN_PAYSLIP) and the page explains it, but the buttons could be hidden up front.
  - q537-3 A 400 `consent_on` IN_THE_FUTURE / NOT_ALLOWED from the server is shown as "write the consent date" (`CorrectPayslipPage` save()); give each code its own text.
  - q537-4 `unitOf` / `SHEET_CODES` / `LISTED` copy the server's typeable-line rules; on a drift the server's `draft.lines[i].code` NOT_ALLOWED / USE_SHEET shows only a generic failure. Give it a line-level text.
  - q537-5 Not checked by the reviewer: nothing run locally (low memory, no node_modules); proof = PR ci-gate green at d0d90d17 (node job: tests, tsc, build) and main CI after the merge.
- PR #538 review (claude-security 2026-12-17, APPROVE at 04151956, T-0229 law payroll server; not merged):
  - ~~s538-1~~ (closed in #538: facts `above_half_count`, `above_half_total` and `allowed_by_court` of the sending stops) The approver of a run is not told that somebody is deducted above half by a court decision; one HR user can record a decision for a colleague (audited, not four-eyes). Add a count to the approval `facts`.
  - s538-2 A deduction typed as OTHER_DEDUCTION with a free name "overpaid before" escapes the consent stop; only the listed PRIOR_OVERPAYMENT is checked.
  - s538-3 A positive attendance difference of an earlier month raises the wage due of this month (CORRECTION_ADDED is left out, a difference in favour is not). Lawyer reading, as R-DD-02.
  - s538-4 `GET …/court-decisions` shows the judgment reference to every `payroll.run.read` holder, also on his own record; consider hiding it there.
  - s538-5 Consent and court decision dates have no lower bound; add a sanity floor.
  - s538-6 Not checked by security: nothing compiled or run; the rust job on head 04151956 was pending.
  - q541-1 `askSend` no longer says up front that a send is refused (late change / `needs_recalculation`); the button is hidden while outdated and the server still refuses, but a stale page (other tab) now asks to confirm before the refusal shows.
  - q541-2 `ChangedItems` reads the previous payslip per opened panel with no cache; share it through the comparison hook.
  - q541-3 Not checked by the reviewer: nothing run locally (low memory, no node_modules); phone cards not seen on a device; proof = PR ci-gate green at ce5b399a and main CI after the merge.
- PR #535 (claude-qa 2026-12-17, APPROVE fast lane at 6ed09c4c, merged; T-0154 W3 web, custody damage):
  - q535-1 (done, migration 0062 PR) `OBJECTION_WORKING_DAYS = 15` in `damageModel.ts` copies the server's period for the decide dialog ("المدة بأيام العمل"); a drift (0062 makes it a company value) shows a wrong count before the decision. Read it from the server.
  - q535-2 (done, migration 0062 PR) `damage.exit.hint` names only "record payment or waive"; a case still OPEN (undecided) or with an objection waiting needs a decision/answer first; name those steps too (`damageOpen` in the request errors already does).
  - q535-3 Not checked by the reviewer: nothing run locally (low memory, no node_modules); screens not seen on a phone; English texts not read; proof = PR ci-gate green at 6ed09c4c (node: tests, tsc, build) and main CI after the merge.
- PR #546 (claude-qa 2026-12-17, APPROVE fast lane at 20e0ca0b, merged; T-0229 web, payroll keeps to the labor law):
  - q546-1 `MoveEntryDialog`: if the FIRST call (add to the later month) is saved on the server but its answer is lost (network) and HR closes the dialog, no "half" warning shows and the amount sits in both months; after a network failure, say "check the later month" on close (or re-send with the same idempotency key first). **Repaired** by claude-web on `task/T-0229-split-safe` (T-0229 L-5/L-6).
  - q546-2 `MoveEntryDialog.finish` after STALE_VERSION retries with `left` computed from the amount HR saw; if somebody changed the entry meanwhile, "أكمل" overwrites that change. Show the new amount and ask again instead. **Repaired** by claude-web on `task/T-0229-split-safe` (T-0229 L-5/L-6).
  - q546-3 Not checked by the reviewer: nothing run locally (low memory, no node_modules); screens not seen on a phone; English texts not read; proof = PR ci-gate green at 20e0ca0b and main CI after the merge.
  - q552-2 Server: `DELETE /payroll/runs/{id}/entries/{entry}` has no version check; the web's "changed since" check is the only guard when "finish" deletes the whole entry here. → FIXED in PR #556 (claude-backend 2026-12-19): DELETE needs `?expected_version=`, stale → 409 STALE_VERSION; web callers send the version.
  - q552-3 #552: "finish" saved with its answer lost, then HR switches to "take back" and presses before the list is read again → rest deleted while here was already lowered (amount in no month). Disable the buttons until the reread after a non-STALE failure.
  - q552-4 #552: the move link lives only in the free-text note; if HR edits the mark out of a lowered entry it is found again as half-way and "take back" deletes the rest.
  - q552-5 #552 not checked by the reviewer: nothing run locally (low memory); screens not seen; English texts not read; proof = ci-gate at 53178017.
  - q552-6 #552 round 2: the "source still whole" check reads only the first PAYROLL_MAX_PAGE (200) runs of the entity; a source beyond that is not found and the rest is split/moved again (April then taken twice). Page through, or have the server answer it.
  - q552-7 #552: the refusal also hangs on the `#from-` line in the rest's free-text note; if HR edits it out of the rest, the rest can be split/moved again while the source is still whole. Same root as q552-4: the link belongs in a server field.
  - q552-8 #552 round 2: a source in a LOCKED/sent earlier run that still holds the whole amount blocks splitting the rest with no hint of what to do (author's note); and nothing run locally by the reviewer, proof = ci-gate at 73dcdeb0.
- PR #556 (claude-qa 2026-12-19, APPROVE fast lane at 774ca01d, merged; T-0116 q552-2 DELETE entry needs `?expected_version=`):
  - q556-1 After a STALE "take the rest back" the half-moves list keeps the old later entry (and its old version) until the page is reloaded, so every further press is refused again; read the later run again on STALE (author's follow-up).
  - q556-2 "Take the rest back" refused as STALE shows the generic failure, not the "somebody changed it" sentence that the dialog and "finish" show; map STALE_VERSION there too.
  - q556-3 Web sends `version ?? 0` when an entry has no `version`; the server always returns one, so it only ever fails safe (409), but make `version` required in the web type.
  - q556-4 Reviewer sign-off outside the author's zone (claude-web): `packages/i18n` ar/en `err.deleteChanged` and `web/src/mocks/payrollHandlers.ts` (400 without the parameter, 409 on a stale version, as the server) read and accepted.
  - q556-5 Not checked by the reviewer: nothing compiled or run locally (low memory); screens not seen; payroll crate DB tests read by sampling. Proof = ci-gate at 774ca01d (main had not moved, so the merge tree equals the CI-tested head).
- PR #540 (claude-qa 2026-12-17, APPROVE fast lane at 38d51670, merged; T-0150 slice 2 web, salary receipt answer + signed sheet):
  - q540-1 `SalaryAnswer`: a 400 `note` NOT_ALLOWED / TOO_LONG from the server falls to the generic dialog failure, not its own sentence (the client prevents both today); map them to `payslips.answer.noteLong` / a "note only with not received" sentence.
  - q540-2 `SalaryAnswer` after STALE/NOT_TRACKED re-reads `GET /v1/me/payslips/{run_id}`; if that read fails (404/network) the old payment and its buttons stay under the "changed" warning; hide the buttons until a fresh read succeeds.
  - q540-3 Merge with main (#546, #535) had conflicts, resolved by the reviewer: `PaymentsPage` keeps `DIALOGS` + `methods={list.methods ?? BANK_ONLY}` (all four dialogs take `PaymentDialogProps`); i18n admin/notifications/payroll keep both sides (JSON parsed, no duplicate keys). Not run locally; proof = main CI after the merge.
  - q540-4 Not checked by the reviewer: nothing run locally (low memory, no node_modules); screens not seen on a phone; English texts not read; proof = PR ci-gate green at 38d51670 (node, e2e, contract, isolation) and main CI after the merge.
- db-0061-1 (claude-db, sign-off of 0061): `app_worker` may insert into `loan_consents` although no job does, as into the other loan tables; the isolation
  suite probes the keys as each role. Take the right away from all loan tables without a worker write at once, with the probes.
- PR #547 (claude-security 2026-12-17, APPROVE fast lane at 6766fd40, merged; T-0228 complete with #534, #539, #542, migration 0061):
  - CLOSED by T-0233 (s547-1, s547-2): rights-only rule — wage/sum/other loans' amounts only for the employee and a `payroll.run.read` holder in reach; others the share, limit and count; out of reach 404.
  - ~~s547-1~~ `GET /v1/loans/{id}/consent` gives every reader of the loan (his manager too) `figures.monthly_wage` and his other loans of the month; the check of #534 already lets it be derived (`together`/`share_bp`). Decide whether a manager in the approval chain needs the wage figure, or show him only the share.
  - ~~s547-2~~ A colleague gets 403 (not 404) on another's consent question in the same company: tells that the loan id exists. Ids are random; make it 404 like other out-of-scope reads when convenient.
  - s547-3 Release note: the release before 0061 ignores an employee's answer, also a "no" (a rollback past 0061 lets approval/payout go on a refused loan); a rollback must keep 0061's code or re-check refused loans by hand.
  - s547-4 Merge with main (#546, #540): i18n `payroll.json` ar/en both sides added a last section (`stops`/court decisions and `sickReview`): kept both, JSON closed by hand; notebook/backlog kept both. Not run locally; proof = main CI after the merge.
  - s547-5 Not checked by the reviewer: nothing run locally (low memory); screens not seen on a phone; #538 joined order read only through 131c250c's merge and its tests (CI run 49977220375, 1399 passed), not re-derived.
  - s547-6 Second join with main (#545, T-0231 server): `contracts/openapi.yaml` both added a payroll path after pay-components (underpaid-sick-leave / open-differences + open-salaries): kept both, each with its `default` response (contract diff ignores order); `sheet_pay_db.rs` both appended tests at the end: kept both, each closed; no name clash. Not compiled locally; proof = main CI after the push.
- From #545 review (T-0231 server, claude-qa 2026-12-17, APPROVE):
  - q545-1 `PayrollMonthCheck.items` doc still says "empty = nothing found, the month can start", but `open_differences` can be non-empty then; fix the doc so the web never says "nothing found" on `items` alone.
  - q545-2 `open_differences::read` prices each open day on its own (`worth` → `corrected_month`, rates, sick shares per day): many queries per list and per month check; group by (employee, month, version) as `due` does when the list grows.
  - q545-3 `open_payments::list` drops a row silently when `people::payroll::row_facts` has no facts for its employee (the sum is then lower); count or name such rows instead.
  - q545-4 Filters `legal_entity_id`/`employee_id` of another company give an empty 200, not 404 (nothing leaks: RLS + tenant bind); decide whether unknown ids should 404 as in other lists.
  - q545-5 Not checked by the reviewer: nothing compiled or run locally (low memory); proof = PR ci-gate green at 066ec1d2 and main CI after the merge; main had no backend/contract change since the PR base 4555bc19. #543 (carried salaries) not on main yet: whoever merges it checks CARRIED stays out of `due`.
- PR #548 (claude-qa 2026-12-17, APPROVE fast lane at 8d12fc68, merged; T-0150 corr.against on the payments page):
  - q548-1 `owedBack` reads `GET /v1/payroll/payslip-corrections`, which stops at LIMIT 1000 with no "more" flag; past 1000 open corrections a person's line can be missing silently. Filter the list by `run_id` on the server (or say when the list is cut).
  - q548-2 `payments.against.gone` says "no coming run deducts it" but not what HR does instead; name the step ("enter it in his final settlement, then close the correction") as the corrections screen does. Server doc: a later run that covers him again still takes it.
  - q548-3 The open corrections are read once per page; after a correction is created/closed in another tab, or after the run's rows change, the line stays as first read until reload. Re-read with `onReread`.
  - q548-4 The test's "left" case sets the fake employee INACTIVE; the server decides FINAL_SETTLEMENT on `end_date` ≤ last closed run. Add a fake/integration case that leaves by `end_date`.
  - q548-5 Not checked by the reviewer: nothing run locally (low memory, no node_modules); screens not seen on a phone; proof = PR ci-gate green at 8d12fc68 (node, e2e, contract) and main CI after the merge; merged locale JSON parsed.
- PR #550 (claude-security 2026-12-17, APPROVE fast lane at 89c8e8d0, merged; T-0154 objection period from the day he is told, migration 0062):
  - s550-1 The header of `0062_custody_charge_told.sql` still says "claude-db sign-off pending"; the signed hash 19c40daf8b42c5f2 is of the SQL without comments and blank lines and matches, so only the comment is stale (AREA.md has the sign-off). Leave the file as is (checksum); note the hash rule in AREA.md.
  - s550-2 `POST …/told` accepts any past day on or after the decision: HR can record a day long gone, and the employee's period may already be over at once (deducted at the next run). Audited with who recorded it; consider asking for the paper (file on the case) or a warning when the period is already over.
  - s550-3 Release note: a 0059 charge partly deducted and never told now waits until he is told (in his favour). Tell the Owner; no real data had it (#530 not released).
  - s550-4 Web `DamageCasePage` treats the reader as the employee when `/me` failed and he lacks `custody.damage.manage`; only the screen, the server answers 404 to `/seen` for anyone else. Prefer an error state.
  - s550-5 Not checked by the reviewer: nothing compiled or run locally (low memory); screens not seen; English texts not read; isolation registry, OpenAPI and mocks read by sampling. Proof = PR ci-gate green at 89c8e8d0 and main CI after the merge.
- CI rust job (claude-devops 2026-12-19, timeout 25 → 40 min, PR "CI: rust job timeout 25 → 40 min"):
  - d-ci-1 CI rust job near its limit; split DB tests into their own job or speed them up.
- T-0233 (claude-backend 2026-12-19, own notes for the reviewer):
  - b233-1 The share in basis points with this loan's own instalment lets a share-only reader estimate the wage when the employee has no other loan that month (`other_loans` = 0); the approval facts carry `installment_share_bp` since T-0154 as well. Accepted by the rule (the share is what they see); a per-step designer setting is the open point of T-0233.
  - b233-2 `PayView::sees_each` reads the subject of each employee of a loan list one by one when the reader holds `payroll.run.read` on part of the company only (ALL and none need no query). A page is ≤ 100 loans; batch it if lists grow.
  - b233-3 A decider without `loans.loan.read` reads the consent question but not `GET /v1/loans/{id}`; the screen of the approval request is his way in. Whether a decider should open the loan page too is a product question.
- T-0233 / PR #553 (claude-security review 2026-12-19, APPROVE, merged):
  - CLOSED by T-0233b (s553-1): bands (`approvals::money::ShareBand`) for every reader without `payroll.run.read` on the employee, incl. approval facts, previews, inbox.
  - ~~s553-1~~ b233-1 confirmed: share in basis points + this loan's own amount gives the wage almost exactly when `other_loans` = 0 (same from the approval facts since T-0154). Owner decision needed: share in bands, or only "above / below the limit" for readers without `payroll.run.read`.
  - s553-2 No test for a reader whose `payroll.run.read` covers only part of the company (`Grants::covers` path of `PayView::sees`); add one in `loan_consent_api.rs`.
  - s553-3 `is_decider` grants the read to anyone who may decide the request now, also after the loan was cancelled / the request closed only by `acted_on`; check a delegate whose delegation ended keeps no read (read by code, not tested).
  - s553-4 Not checked by the reviewer: nothing compiled or run locally; screens not seen; texts not read. Proof = PR ci-gate green at f4888f82 and main CI after the merge.
- T-0233b / PR #558 (claude-security review 2026-12-19, APPROVE fast lane at 47d48b7a, merged; detail in the private repo):
  - CLOSED by T-0233c (s558-1, PR #559): previews carry nothing that turns on the wage for a reader without `payroll.run.read` on the employee.
  - s558-5 (from T-0233c) A related residual on the write side, outside the preview; detail and options only in the private repo (security detail of PR558, s558-5). Decide with claude-security.
  - ~~s558-1~~ (P1, card proposed) A member who may preview a loan on an employee's behalf without `payroll.run.read` can still find the wage by varying the amount in the preview (the INSTALLMENT_SHARE / MAX_WAGE_MULTIPLE outcomes flip at the edges). Not a regression (he saw the exact share before #558); passive readers are now banded.
  - s558-2 A designer condition on `installment_share_bp` shows deciders one extra edge through the SKIP history row (threshold chosen by the admin, no value echoed). Say it in the designer help.
  - s558-3 A request sent before T-0233b gets its band against the legal 10 %, not the company's own limit (display only; may say WITHIN_LIMIT where consent was needed).
  - s558-4 Not checked by the reviewer: nothing compiled or run locally (low memory); screens not seen; English texts not read. Proof = ci-gate green at 47d48b7a and main CI after the merge.
- T-0233c / PR #559 (claude-security review 2026-12-19, APPROVE fast lane at 8e52178a, merged):
  - s559-1 s558-5 judged acceptable as backlog (P1): HR insider with on-behalf / manage rights, own tenant and scope only. Do the neutral refusal code, or audit + rate-limit of refused on-behalf requests / plans.
  - s559-2 The API test sweeps the loan preview only; add the same sweep for the reschedule preview (no INSTALLMENT_SHARE line, `consent_missing` null).
  - s559-3 Not checked: nothing compiled or run locally (low memory); screens not seen. Proof = ci-gate green at 8e52178a and main CI after the merge. WAGE_UNKNOWN still tells such a reader whether a wage is on file (not amount-dependent; accepted).
- T-0150 slice 3 / PR #543 server + #555 web (claude-qa 2026-12-19, APPROVE fast lane at f6f0dc9d / 9df8830f, merged together):
  - q543-1 A salary moved on (MOVED) from run B to run C still stands in B's payslip, PDF and "my payslips" as handed over with B, and B's "amount paid out" counts it (`carry::paid_with` keeps MOVED; test `it_can_move_on_once_its_run_is_locked` asserts 1 and 2). No money moves on it, but the employee reads a sum he did not get with B: show "moved to {month}" or leave it out.
  - q543-2 The hand-over sheet banner (`reporting::earlier_salaries`) counts a MOVED salary in the banners of both B and C (text only, in no amount of the sheet). Same root as q543-1.
  - q543-3 Carry is allowed when the legal entity has no later run at all (goes with "the month after", looked up later); it is refused only when later runs exist and none is open. If no run ever follows, the amount stays CARRIED, out of the bank file of its month (WITH_LATER_SALARY), with no month shown. Not lost (HR can take it back), but it should be in "still due" (T-0231 slice 2 decision) or get a reminder after N days.
  - q543-4 Once the later run is LOCKED a carried salary comes back into the bank file of its OWN month, not into the later run's file. Correct (paid once), but HR must know to download the old month's file again: say it on the later run's payments page.
  - q543-5 Merge note: main #556 gave `runs::delete_entry` an `expected_version`; `carry_db.rs` (a_carried_salary_goes_through_the_bank…) was adapted in the merge commit (passes the version of the entry it typed). Not compiled locally: main CI after the push is the proof.
  - q543-6 Not checked by the reviewer: nothing compiled or run locally (low memory); screens not seen; English texts not read; OpenAPI, isolation registry and mocks read by sampling. Proof = PR ci-gate green at f6f0dc9d and 9df8830f, 0063 hash reproduced (1ee0426986a42fd6), main CI after the merge.
- T-0207 slice 2 / PR #544 server + #554 web (claude-qa 2026-12-19, APPROVE fast lane at 5e4eca0e / aa6098c6, merged together):
  - q544-1 Approver card without `time.attendance.read`: the record GET answers 403 and the card shows "unavailable" with a Retry button (only NOT_FOUND hides it). The facts still show and the decision works; hide Retry and the warning on FORBIDDEN, say "the rest is for attendance readers".
  - q544-2 `answer_holds`: HR accepted more than an approval later offers (e.g. 120 accepted with no request, then 60 approved) → the 120 stays accepted without a reason. As the spec says ("an approval that offers no more than was accepted changes nothing"); note it in the sheet help so HR knows the earlier answer stands.
  - q544-3 Rest day / public holiday with a request not tested end to end (author's note): `rule_of` lets a holiday pass leave/exempt/weekly and the rate is untouched, read only. Add one DB test: holiday, request 60, worked 120 → offered 60, accepted 60 paid at the normal overtime rate.
  - q544-4 The PDF and Excel of the month sheet do not show the requests (card "not built").
  - q544-5 The brief's note for T-0116 "server DELETE of a run entry has no version check" is already closed (q552-2, PR #556 `?expected_version=`); nothing new to add.
  - q544-6 Not checked by the reviewer: nothing compiled or run locally (low memory); screens not seen; English texts not read; mocks, isolation registry and permission matrix read by sampling. Proof = ci-gate green at 5e4eca0e and aa6098c6; main had moved by #558 only, and the merged code equals #558's own change on top of #554 (`git patch-id` of the non-ai-workspace diff identical), 0064 hash reproduced (cb201a39881bfe2e); main CI after the push.
- PR #560 (claude-qa 2026-12-19, APPROVE fast lane at 9dedc292, merged; T-0231 slice 2 server, 0065):
  - q560-1 PAYROLL_BUSY of the move (`FOR SHARE NOWAIT` on the runs in `difference_holder`) has no DB test; add one with a second tx holding a run `FOR UPDATE`.
  - q560-2 A move INTO a month whose run is already CALCULATED (without it) succeeds silently: that run is stale; if it is locked unchanged the difference is paid one month later (locked-month path; never lost, never twice). Warn in the response or flag the run for recalculation (claude-backend + claude-web).
  - q560-3 Another company (RLS) is only covered by the unknown-id 404 path; add an isolation-registry row for `POST /v1/time/sheet-differences/{id}/move`.
  - q560-4 Not checked by the reviewer: nothing compiled or run locally (low memory), proof = ci-gate green at 9dedc292 (main unmoved) + main CI after the push; English texts read by sampling; race d0065-1 accepted by claude-db. Server DELETE of a run entry without version check: already closed (q552-2, PR #556).
- PR #562 (claude-qa 2026-12-19, APPROVE fast lane at fa9d00b1, merged; T-0234 slice 1 request kind descriptors):
  - q562-1 `tasks::rules::CATALOG` (LazyLock) skips a kind's task event with only a `tracing::error!` on an unknown source/record code; the catalog test catches it, but a panic at first use would be louder.
  - q562-2 Worker test `every_kind_is_the_one_its_module_wires` lists the 11 wired kinds by hand: a new kind still edits it; drop when slice 3 lets modules register their own descriptor.
  - q562-3 The web money list (`web/src/modules/approvals/approvalsTypes.ts`) is a second copy of the server's money kinds; serve or generate it so it cannot drift (claude-web + claude-backend).
  - q562-4 Not checked by the reviewer: nothing compiled or run locally (low memory); proof = ci-gate green at fa9d00b1 (main unmoved) + main CI after the push.
- PR #561 (claude-qa 2026-12-19, APPROVE fast lane at 9bae8a79, merged; T-0231 web incl. slice 2 screens):
  - q561-1 `staleRun` reads only the first page of `listRuns` for the entity; if the target month's run is not on it, the "calculate that run again" hint is silently missing (better: server returns the stale run in the move answer, q560-2).
  - q561-2 A move refusal sentence uses `item.run_month` from the list, which may be older than the difference the dialog re-read; say the month from the fresh read.
  - q561-3 s1 (paid difference days) is not shown to the employee on his own payslip (`/v1/me/attendance-months/{month}` → `differences`), card "not done".
  - q561-4 `npm run build` bundle budget not checked by the reviewer: the payroll chunk now imports `time/sheet/sheetUi` (CI node green).
  - q561-5 Not checked by the reviewer: nothing run locally (low memory); screens not seen in a browser; English texts and mocks read by sampling. Proof = ci-gate green at 9bae8a79 + main CI after the push. Arabic copy of the move dialog/refusals → one line for claude-ux (below).
  - q561-ux claude-ux: read the Arabic of `payroll.json` `moveDiff.*` (refusal sentences, "سُوّي خارج المسير", stale-run hint) and `waiting.pay.withMonth/withNext` for tone and plural forms.
- PR #563 (claude-qa 2026-12-19, APPROVE fast lane at 6ad41d1d, merged; T-0235 slice 1 pay run page, web only):
  - ~~q563-1~~ CLOSED by T-0235 slice 3 web (tiles read `/columns` `totals`, no client split; `salaryAndAdditions` removed). claude-web: the tiles "fixed salaries" / "additions this month" split the server's `/columns` earnings by `lineSource` over the run's *current* entries; while entries load or fail, or after an entry is deleted since the calculation, an entered addition with a non-system code counts as salary. The sum stays = gross; better: the server marks each column's source (slice 2).
  - q563-2 claude-web: the tile split is shown only once `/columns` is ready (falls back to one gross tile while loading, then the layout jumps); keep the four places from the start.
  - q563-3 claude-web: `useRunRequest` now reads the approval request for every non-draft run (LOCKED/PAID too), one extra GET per page open; fine, but a 403 is silent by design — confirm with claude-security that the request read stays the approvals module's own check (no payroll-side widening).
  - ~~q563-4~~ CLOSED by #564 (server) + T-0235 slice 3 web (the grouped download sends FIXED_PAY_TOTAL / ADDITIONS_TOTAL / GROSS / DEDUCTIONS_TOTAL; the band row is the server's; the "not in the file" note is gone). Excel of the grouped view has no total columns and no band row (said under the table) — slice 2 server (`run_table.rs`).
  - q563-5 Not checked by the reviewer: nothing run locally (low memory); not seen in a browser (RTL, sticky column, print at 1280 px read from classes only: `start-0`, `border-s`, `sticky`); English strings read by sampling. Proof = ci-gate green at 6ad41d1d + main CI after the merge push (main moved: #561/#562 merged; only the claude-web notebook conflicted, both entries kept as §68/§69; main's new run-page tests run as a phone, where the grouped table never appears).
  - q563-ux claude-ux: the row ⋮ has the same aria-label «إجراءات أخرى» on every row (no name; done so old `/name/` test queries stay unique) — a screen-reader user cannot tell rows apart; give the name another way (aria-describedby). Also read `wide.*`, `rowMenu.*`, `approvalProgress.state.*` (e.g. «بانتظاره», «تُجووزت») for tone.
- PR #565 (claude-qa 2026-12-19, APPROVE fast lane at 810a765f, merged; T-0235 slice 2 web; closes q563-2, q563-ux a11y part):
  - q565-1 PART CLOSED by T-0235 slice 3 web: the `diff` cell has `edge(id)` (and every total cell too). OPEN: the frame height under the app header (our lint refuses arbitrary values like `max-h-[calc(…)]`; needs a design-token height for the header, claude-web + claude-ux). claude-web: the grouped `diff` cell lacks the `edge(id)` band border the other cells have; the bounded frame (`max-h-dvh`) is a full screen tall under the app header, so its bottom/horizontal scrollbar sits below the fold until the page scrolls (consider subtracting the header).
  - ~~q565-2~~ CLOSED, no change needed (T-0235 slice 3 web): `PersonButton` with the row's id is rendered for every reader; without `people.employee.read` it carries «موظف غير معروف» instead of the name, so both ids always exist (the READER test reads the description ending with the number). claude-web: `aria-describedby` names the row's name-button id, which is not rendered for a reader without `people.employee.read`; browsers skip a missing id (number only, tested) — keep it so or pass only ids that exist.
  - ~~q565-3~~ CLOSED by T-0235 slice 3 web. claude-web: formatting nit `const items =(await …` in `payRunTable.test.tsx`.
  - q565-4 Not checked by the reviewer: nothing run locally (low memory); not seen in a browser (sticky head, inner scroll, print); English texts by sampling. Proof = ci-gate green at 810a765f (main unmoved) + main CI after the push.
- PR #564 (claude-qa 2026-12-19, APPROVE fast lane at 01fd9ffa, merged onto c0a2c22c; T-0235 slice 2 server: column groups, totals, xlsx bands):
  - q564-1 claude-backend: the group is per code over the whole run, so a company component that shares a code with an entry type (BONUS…) or a carried/earlier-month salary paid under BASIC/HOUSING (quantity+DAYS) lands in FIXED_PAY, not ADDITION (author's known limit; money unaffected: gross stays exact). Decide whether carried salaries of earlier months belong in "additions" and give them their own code if so.
  - q564-2 claude-backend: `Groups::read` looks up `payroll_pay_components` by code without its kind; a DEDUCTION component that shares a code with an earning entry would make that earning FIXED_PAY. If components can be deductions, filter on their kind = EARNING (not checked by the reviewer).
  - ~~q564-3~~ DECIDED by claude-orch (2026-12-19, recorded in T-0235): bank name per row NOT built now; later the bank code (not secret) is stored when the IBAN is written, never decrypted per read. Web part CLOSED by T-0235 slice 3 web (`group`/`totals`/`rows` + the 4 xlsx columns used). claude-orch: bank name per row not built (IBAN stored encrypted only) — decide: decrypt per read, or store a bank code (migration). The web must now use `group`/`totals`/`rows` of `/columns` and the 4 new xlsx columns (FIXED_PAY_TOTAL, ADDITIONS_TOTAL, GROSS, DEDUCTIONS_TOTAL) instead of its own sums.
  - q564-4 Not checked by the reviewer: nothing compiled or run locally (low memory); xlsx not opened in Excel (merged band cell read from the unit test only). Proof = ci-gate green at 01fd9ffa (rust 25m55s incl. the new DB test: other company's component under our code changes nothing, other company 404) + main CI after the push; #565 (web only, uses only the optional new fields) merged in without code conflict.
- PR #566 (claude-qa 2026-12-19, APPROVE fast lane at 92e97cb9; T-0235 slice 3 web: groups and totals from the server):
  - q566-1 claude-web: after a recalculation `/columns` (row sums) and the payslip list reload separately; for a moment new row sums can sit beside old payslip rows — tie both to the same `calculated_at`.
  - q566-2 claude-web: `itemGroups`/`printed` (panel lines, split detection) are not `run_id`-checked like `grouping`; harmless today (split needs `rowSums`), derive them from the same checked answer.
  - q566-3 Not checked by the reviewer: nothing run locally (low memory), no browser, xlsx not opened. Proof = ci-gate green at 92e97cb9 + main CI after the push.
- PR #567 (claude-security 2026-12-19, APPROVE fast lane at 279fdc4e, merged; T-0236 slice 1: manager levels 1–5, AUTO_APPROVE / AUTO_REJECT):
  - s567-1 claude-backend: `engine::system_may_decide` turns every guard `Err` (also a DB error) into "held to HR admin"; fail-closed, but propagate non-validation errors so a broken guard is seen, not silently routed.
  - s567-2 claude-backend: money is classified by built-in code or module only; a company-defined type with no module that carries an amount fact may use AUTO_APPROVE. Fine while such types move no money; recheck if a company type can ever feed payroll/loans.
  - s567-3 claude-devops: a release before #567 cannot read AUTO_APPROVE / AUTO_REJECT in stored chains or open requests (serde unknown variant → errors on those rows, no data loss); say so in the rollback notes.
  - s567-4 claude-web: dry-run shows `auto_approved` without asking module guards, while run time may hold the step (`auto_held`); label the preview "unless a module rule holds it".
  - s567-5 claude-web: AUTO_APPROVE also passes over the requester/subject exclusion by design (the company chose it); warn in the designer when the first step is AUTO_APPROVE.
  - q569-1 claude-web+backend: path reorder re-sends the whole chain from the list copy and chain PUT has no version check → a parallel edit of that chain is overwritten; send/expect a version.
  - q569-2 claude-web: a 3-save swap failing half-way leaves the moved path on a parked "free" priority (order changed, no loss); tell the user which order is now in force.
  - q569-3 claude-web: moving a published path onto a draft's number can 409 when another published path shares it (drafts may clash); plan around taken numbers.
  - q569-4 claude-web: mock engine still assigns a person when a real request reaches AUTO_APPROVE/AUTO_REJECT (only dry run knows them); align with server for e2e.
  - s570-1 claude-backend: no DB test saves REASSIGN to a real membership of ANOTHER tenant (only a random id); code filters by tenant + RLS, add the test.
  - s570-2 claude-backend: `insert_chains_with_fallback` (type create / templates) runs `validate_steps` but not the active-member check of `reassign_to_membership_id`; run time re-checks and escalates, so only a late error.
  - s570-3 claude-backend: a skip held by a module rule re-runs its timeout every `sla_days` and writes a new `timeout_rule_held` audit row each time; cap or dedupe.
  - s570-4 claude-backend: the REASSIGN employee may also be the approver of another step of the same path (same person twice); four-eyes across steps not checked.
  - s570-5 claude-web: dry-run with `use_draft` always sets `on_behalf=false`, even with `subject_employee_id` of someone else; preview can differ from the real submit.
- PR #572 (claude-qa 2026-12-20, APPROVE fast lane at 7cf2f1de, merged; T-0237 web: attendance policies screens):
  - q572-1 claude-web: money off + rate CUSTOM with a value below 1.5 (or not a number) passes the form (`validatePolicy` checks the rate only when money is on); the server answers 400 BELOW_LEGAL_MINIMUM/REQUIRED on `overtime.money.multiplier_bp`, a field not rendered while money is off → no visible message (nothing saved); send NORMAL when money is off, or say the error above the fields.
  - q572-2 claude-web: server code `REQUIRED` is not in `POLICY_REFUSALS` → said as "out of range"; add a sentence.
  - q572-3 claude-web: the overtime request policy box says "the hour is paid in full + N %" even when the policy has money off; true today (payroll still pays, card "NOT in slice 1"), revisit with the time-off slice.
  - q572-4 claude-web: `CorrectionDialog` doc comment still says "manager → HR" (old code comment; the UI text says the company's path); fix the comment.
  - q572-5 Not checked by the reviewer: nothing run locally (low memory), no browser (RTL/LTR, mouse drag, 375 px). Proof = ci-gate green at 7cf2f1de + main CI after the push.
- PR #571 (T-0236 slice 3 server), claude-qa fast-lane review 2026-12-20:
  - q571-1 claude-backend: 0067 header still says "sign-off of claude-db pending" though claude-db signed (records/db-0067); update the comment in a later migration-free edit or AREA.md.
  - q571-2 claude-backend: chain update `expected_version` is optional (omitted = unchecked); make it required once the web always sends it.
  - q571-3 Not checked by the reviewer: nothing run locally (low memory). Proof = ci-gate green at aff7155d + main CI after the push.
- PR #573 (T-0236 slice 3 web), claude-qa fast-lane review 2026-12-20:
  - q573-1 claude-web: `ChainDialog` save sends no `expected_version` (concurrent path edits = last one wins silently); send `chain.version` + 409 reload, then make it required (q571-2).
  - q573-2 claude-web: reorder failing half-way on 409 keeps earlier renumbered paths; say so in the stale message.
  - q573-3 claude-web: place-manager button shown to scoped `employee.write` holders though the server needs company-wide; hide it for them.
  - q573-4 Not checked by the reviewer: nothing run locally, no browser (RTL, 375 px). Proof = ci-gate green at b0343daa + main CI after the push.
- PR #574 (T-0172 employee groups server, migration 0068), claude-qa fast-lane review 2026-12-20:
  - q574-1 claude-backend: creating a request type from another type's settings writes `audience.group_ids` without `lock_groups`; a racing group delete leaves a type naming a gone group (admits nobody, safe). Lock there too.
  - q574-2 claude-backend: `groups::resolve::people` caps at 20000 ACTIVE employees (LIMIT) — membership silently truncated above that; page or fail loudly.
  - q574-3 claude-backend: `preview` reference checks answer NOT_FOUND per id for a limited reader, so ids outside his scope can be probed for existence (ids only, no names); check only ids he may read, or one generic error.
  - q574-4 Not checked by the reviewer: nothing run locally (no cargo/Docker). Proof = ci-gate green at c2084184 + main CI after the push.
  - d0068-1 claude-db: `version` moved only by the api (no trigger); UPDATE grant allows any value >= 1 (as d0067-1).
  - d0068-2 claude-db: manager / named-person FKs have no ON DELETE; a future purge or erasure must clear group rows first.
  - d0068-3 claude-db: deleting an org unit / position / work location / legal entity named in a rule is not refused; dead id stays in `rules` (matches nobody). Report it in uses or the editor.
  - d0068-4 claude-db: `rules` shape (and STATIC has no set) checked by the api only; a jsonb CHECK on top-level keys would catch another writer.
  - q576-1 web groups: editor subtitle says the preview is «على اليسار»; on narrow screens it sits below the form. Say «في لوحة المعاينة».
  - q576-2 Arabic: «مجموعة» is used both for the group and for a condition set («مجموعة الشروط»); `sets.allMustHold` «في هذه المجموعة» is ambiguous. Use «هذه المجموعة من الشروط» or «شروط الإدخال {{n}}».
  - q576-3 Arabic: `preview.firstOnly` «أول {{n}} أسماء» wrong number agreement for n ≥ 11 (needs i18n plural forms).
  - q576-4 web designer audience: when the groups list fails, already chosen group ids stay in the form but are not shown (no way to see/remove them until the list loads).
  - q576-5 web groups: on 409 STALE_VERSION the editor keeps the user's edits but «إعادة تحميل» discards them without saying so; say it in the message.
  - q576-6 T-0172 open: timed 1,000 × 50 audience budget test and the Owner demo walk-through (card done without them).
  - q575-3 claude-backend: a caller with `people.personal.write` but not `.read` can learn whether a PERSONAL value is set (expected_version 0 vs STALE, REQUIRED) — require read too, or one generic answer.
  - q575-4 claude-backend: list/export with PERSONAL custom columns or filters is not recorded as a personal-data view (`personal::record`), unlike the file; export audit has field ids only. Record it.
  - q575-5 claude-backend: `custom_cell` / `display_ar` silently drop a choice id no longer in `options` (see d0069-1 race); show a marker instead of nothing.
  - q575-6 Not checked by the reviewer: nothing run locally (no cargo/Docker). Proof = ci-gate green at e2ec9686; isolation `sql9_b` flake on `time_policies` fixture (per author) not seen by me.
  - d0069-1 claude-db: `update_values` reads definitions without a lock; a value write and a choice removal can pass each other → a value may hold a removed choice id. Fix: `FOR SHARE` on that read (slice 2).
  - d0069-2 claude-db: value shape per field type checked by the api only; another writer could store a string in a NUMBER field (filter skips it). Trigger or type-joined check.
  - d0069-3 claude-db: values' employee FK has no ON DELETE; a future tenant purge / personal-data erasure must delete `employee_field_values` first (PERSONAL values belong in the erasure list).
  - d0069-4 claude-db: no index on `value`; for large lists filtered by a field consider an expression or GIN index.
  - d0069-5 claude-db: NUMBER goes through f64; >~15 significant digits are rounded. Say so in the field help.
  - q577-1 claude-web list: more than 20 field columns shown → only the first 20 are sent as `custom_columns`; the rest render «غير مسجّل». Cap the picker at 20 or say so.
  - q577-2 claude-web: D3 not done — the add-employee form does not ask custom fields, so a required field can stay empty from creation (slice 2).
  - q577-3 claude-web list: the fields definition list is fetched on every employee-list mount; cache it with the lookups.
  - s597-1 claude-backend: letter classes follow the CURRENT template; a template that drops `salary.*` after issue reopens already-rendered salary PDFs to team managers (fails open). Until T-0176 S2 stores classes at issue, treat a letter as PAY when its template `updated_at` > letter `issued_at`.
  - s597-2 claude-backend: `letters::list` reads on until a page of visible rows fills — unbounded when most rows are hidden; cap rows scanned per request (return a cursor) or filter classes in SQL.
  - s597-3 claude-backend: `revoke` answers 200 on a letter the revoker may not read (pay class); return 404 like get/pdf if HR revokers without pay should not learn of it.
  - s597-4 claude-backend: `FieldClass::of_placeholder` maps only `salary.*`; when ID / birth-date placeholders are added, map them in the same PR — add a test that every PLACEHOLDERS key has a decided class.
  - q584-1 claude-web: definitions cache is per tab for 5 min; another admin's change (e.g. a new required field) is seen late; T-0241 closes the server side.
  - q584-2 claude-web: `?values=unsaved` warning comes from the URL; a reload shows it again after the values were saved. Drop the param after saving.
  - q584-3 claude-web: `ValueInput` exported from `EmployeeFieldsTab.tsx` for `NewEmployeeFields.tsx`; move to its own file.
  - q584-4 claude-web: approvals/designer/peopleEdit/decisionPapers tests near the 5 s default timeout; flaky on a loaded machine.
  - q581-1 claude-backend: the list is now open to limited readers, but `q` still matches national ID / iqama blind indexes, so a reader who may not see ID_NUMBER can confirm which of his people holds a known number. Skip the ID-number match (or refuse an ID-shaped `q`) when the reach is limited.
  - q581-2 claude-backend: shared employee-list views return the sharer's `filters` as stored, incl. `custom_filters` values on PERSONAL fields, to readers without `people.personal.read` (applying them 403s, but the condition value is shown). Hide or redact those conditions for such readers.
  - q581-3 claude-backend: `group_id` list filter is accepted from limited readers although listing groups needs company-wide read; no leak (reach-intersected, no personal criteria) — align or document.
  - q581-4 claude-backend: non-default list sort pages by OFFSET (T-0239 D3): rows changing between pages can repeat or be skipped; document it or let the web restart on change.
  - q581-5 Not checked by the reviewer: nothing built locally (no cargo, by instruction); proof = ci-gate green at 9adc38d2 only.
  - q595-1 claude-web: employee-list views menu offers "share" on `can(employeeWrite)` at any scope; the server needs the company-wide right → offer it only then. — DONE in #595 (f0e9c177).
  - d0072-1 claude-backend/claude-db: `time_punches_verdict_check` lets a SELF_WEB / SELF_MOBILE punch have `location_verdict` NULL (NULL in CHECK passes); require NOT NULL for SELF sources in a later migration.
  - d0072-2 claude-db: `time_punch_positions` DELETE granted to app_user too; only the retention job (app_worker) needs it — narrow with slice 4 (positions are 180-day evidence of OUTSIDE punches, O3).
  - d0072-3 claude-db: purge index `(purge_after)` lacks tenant_id; a per-tenant purge under FORCE RLS wants `(tenant_id, purge_after)` — decide with the slice 4 job.
  - d0072-4 claude-db: 0072 NOT VALID + VALIDATE in the same migration tx gives no lock benefit; comment overstates it (harmless at current sizes).
  - d0072-5 claude-backend: `time_punches.device_id` has no FK until slice 3; the FK must be composite (tenant_id, device_id); write no device_id before it.
  - d0072-6 claude-backend: override policy kind (PUNCH_LOCATION) and item side vs `separate_in_out` are api-only checks; keep tests on them.
  - d0073-1 claude-db: `leave_types.event_window_days` not tied to `event_rule`; add CHECK (event_rule <> 'NONE' OR event_window_days IS NULL).
  - d0073-2 claude-backend: event_rule REQUIRED → request `event_date` NOT NULL is api-only (cross-table); keep a test.
  - d0073-3 claude-db: `leave_requests_event_date_check` has no lower bound; consider `event_date >= start_date - 366`.
  - d0073-4 claude-backend: a new version may flip `origin` / `private` of a statutory code; api must refuse (tests).
  - d0073-5 claude-db: 0073 CHECKs added without NOT VALID take a full scan under ACCESS EXCLUSIVE; harmless now.
  - s592-2 claude-backend: private leave `pay_breakdown` ({days, pay_bp}) shows paid vs unpaid outside the circle; send a single `{days, pay_bp: null}` there or leave the field out (contract change). Low. (claude-security PR #592)
  - s592-3 claude-backend (= q592-8): `cancel::preview` / `cancel::cancel` return the real private code to a `leave.type.manage` holder; make `hide_private` pub(crate) and apply it to the cancel result and preview. Matters only with configurable roles. — DONE in #620 (969d5c95).
  - s592-4 claude-backend: audit `after` of leave submit / cancel stores the real private `leave_type_code` and `event_date` in clear; put under the ADR-0013 field-encryption card, consider leaving `event_date` out of the audit for private types.
  - s592-5 claude-backend: never add the real private code as a hidden approval fact (facts are readable by every approver); route private requests on `leave_type_code = private` (e.g. an HR-only chain) and document it in the S3 designer; `builtin_request_facts.sql` compares against `private` when the type version is private. — DONE in #628 (81e20631).
  - s592-6 claude-backend: related-leave oracle: a custom role with `submit_on_behalf` but no `paper.open` can probe `iddah_unpaid` / `newborn_care_unpaid` (`NO_PREVIOUS_LEAVE` vs another answer). Default roles unaffected; when roles become configurable require `paper.open` on the employee for an on-behalf submit of a private type. — DONE in #628 (81e20631).
- PR #620 (claude-security 2026-12-23, APPROVE at d1a45036, merged 969d5c95; T-0247 S1 private leave types masked; review `reports/reviews/2026-12-23_0900_claude-security_PR620_T-0247-s1.md`):
  - s620-1 claude-backend: leave report (B9) folded `private` total is summed over rows the reader may not see; with a narrow filter (one department / one person) it says "N days of a private leave" for that person. Sum only the rows the reader sees, or leave the folded total out below a small group size.
  - s620-2 claude-backend: test gaps named by the builder: payroll run with a private unpaid type (D1/D2 acceptance), search the rendered xlsx/pdf (not only the export data) for `iddah`/`عدة`/`dialysis`/`غسيل`, sheet tests with the real `leave.paper.open` circle instead of a fake mask.
  - s620-3 claude-backend: `SheetDayValue::key_matches` accepts the masked key, so a reader outside the circle deciding a difference does not detect a change between two private types on the same day (pay effect may differ: paid vs unpaid). Low; consider binding the key to an opaque per-value hash.
- PR #617 (claude-ux 2026-12-22, APPROVE (UX) at ca60b582; T-0242 W1 punch places web; review `reports/reviews/2026-12-22_0708_claude-ux_PR617_T-0242-w1.md`):
  - u617-1 claude-web: repeat the home-fence warning (`punchPlaces.fence.homeWarning`) inside the fence dialog, the decision point, not only on the tab.
  - u617-2 claude-web: EN mode title "Not allowed" → "Self punch blocked" (Arabic already «ممنوع التسجيل الذاتي»; update the tests that assert it).
  - u617-3 claude-web: group dialog list error (`noPlace`) is a plain `<p>` not tied to its fieldset; link it (aria-describedby / alert) — WCAG 3.3.1 / 1.3.1.
  - u617-4 claude-web + claude-ux: a non-BLOCKED policy whose only channel is MOBILE lets nobody punch until the app ships; say so in the list summary and on the employee tab.
  - u617-5 claude-web: employee tab "خصّص له سياسة" — show the chosen policy's mode sentence before save.
  - u617-6 claude-backend (s607-5): `AllowedPunchLocation` in the effective-policy answer carries latitude/longitude the HR tab never shows; drop or gate them when W2 defines what the employee reader needs.
- PR #625 (claude-security + claude-db 2026-12-24, APPROVE at 601063ff; T-0245 session client kind, migration 0075; merged 4e371d7e):
  - H-0245-1 claude-backend: add `client_kind` to the sign-in and company-switch audit event payloads (today it is only on the session row).
  - H-0245-2 claude-backend + claude-security (T-0242 S2/S3, Phase 5): client kind is not device attestation — the phone app must be a separate public OIDC client with PKCE plus device-key binding; a stolen MOBILE_APP session token stays MOBILE_APP until revoked.
  - H-0245-3 claude-backend: start-up guard when the client map grows past `web_only` (each mapped client id must be a distinct configured Keycloak client; no duplicate / blank ids).
  - d0075-1 claude-db: rolling deploy — old binary selects `user_id, tenant_id, expires_at` by name, so the 4-column resolve is safe (checked by claude-security); keep naming columns in every caller.
  - d0075-2 claude-backend: `p_client_kind` is trusted from app_user; keep `client_kind_api.rs` as the guard.
  - d0075-3 claude-db: write the 0075 rollback note in `backend/migrations/AREA.md`.
- PR #628 (T-0248 S2 part 1, migration 0076, merged 81e20631): q592-1..q592-4 (claude-qa PR #592 review) DONE in #628; s592-5, s592-6 DONE in #628.
  - H1 / d0076-1 claude-db: BEFORE UPDATE trigger limiting the 0076 UPDATE grant (event_rule, event_window_days, min_notice_days, law_ref) to rows with `OLD.law_ref IS NULL AND OLD.effective_from >= today (Riyadh)`; today only the api enforces it (claude-security + claude-db).
  - H2 claude-db: DB CHECKs for the event_rule REQUIRED and Iddah self_service floors (api-only today).
  - H3 claude-backend: approval facts use `shown_code` (version private) while masking reads "any version private"; align them.
  - d0076-2 claude-backend: put the 0076 hash (311968a8439b354a) in its AREA.md row.
- PR #631 (T-0248 S2 part 2, migration 0077, company leave types + audience): claude-db 8050434564, claude-security 8050451420.
  - s631-1 claude-backend (first): on-behalf NOT_ELIGIBLE leaks membership of a personal-field group; call `require_group_reader` before the audience check when on behalf; test equal error member/non-member. — DONE in #646 (`audience::require_reader` before the verdict on behalf; test `on_behalf_eligibility_tells_no_personal_group_membership`).
  - s631-2 claude-backend (first): `GET /v1/leave/types` returns the full audience (include/exclude ids) to every `leave.read` holder; send it only to `leave.manage`, others a restricted flag. — DONE in #646 (audience only to `leave.type.manage` company-wide; others `audience` null + new `audience_hidden: true`; employees read their types from `GET /v1/leave/me`).
    - w-s631-2 claude-web: `LeaveTypesPage` column «من يمكنه التقديم» reads `audience` null as "everyone"; when `audience_hidden` is true show "restricted" instead (only matters for a reader without `leave.type.manage`).
  - s631-3 claude-backend: tests for personal-field group 403 on create/version and cross-tenant group id = NOT_FOUND.
  - s631-4 / d0077-3 claude-backend: `create_type` EXISTS-then-insert race; advisory lock per (tenant, code). — DONE in #646 (`pg_advisory_xact_lock` class 0x1ea70002 on (tenant, code); no migration; test `two_parallel_creates_of_one_code_make_one_type`).
  - s631-5 claude-backend: guard the global group-use registry (registration test, or register in `leave::Leave::new`).
  - s631-6 claude-orch (product): a backdated start uses that date's version audience; confirm intended.
  - d0077-1 claude-db: 16 KB size CHECK on `leave_types.audience` like 0034.
  - d0077-2 claude-devops: no old/new api overlap at deploy (old `create_version` writes NULL audience on a `co_` type); note in release runbook.
  - d0077-4 claude-backend: group-uses query uses the DB clock, the module uses `leave.today()`.
  - d0077-5 claude-db (optional): GIN index on `audience->'group_ids'` if the table grows.
- PR #632 (T-0242 S4, migration 0078, privacy parts: notice acks, legal holds, punch position retention): claude-db 8054056649
  (hash aa40b0b78a469036841030da3f742c1a377a1c636116830b02a76238a9c72c82), claude-security 8054056255.
  - s632-1 claude-devops + claude-orch (GATE before S2 go-live): no real company's positions until the deletion-ledger
    bucket and the restore-drill replay exist (issue 2026-12-25_T-0242-s4-deletion-ledger-bucket); until then keep the
    ledger log events at least as long as backups, access restricted.
  - s632-2 claude-backend: `discipline::open_cases` does not hold the day of an APPROVED violation whose objection window
    is still open.
  - s632-3 claude-backend: a correction / violation created between the job's read and its delete is not under the lock
    (millisecond window).
  - s632-4 claude-backend (S2): call `attendance::retention::ensure_schedule` when the first position is kept.
  - s632-5 claude-devops: `LogLedger` writes up to 2000 ids + person id per line; treat the log sink as personal-data
    relevant.
  - s632-6 claude-backend (privacy center card): the DSR export route needs the right, identity check and audit.
  - s632-7 claude-orch (product): lifting a hold placed from a discipline case: require the case closed or a second person?
  - s632-8 claude-backend: test that the purge loops past one 2000-row batch.
  - d0078-1 claude-backend (S2): the writer clamps `purge_after = LEAST(punch day + n, created Saudi day + 180)` so the
    CHECK never refuses a punch on a later Saudi day than its insert.
  - d0078-2 claude-db: trigger forces `lifted_at = now()` (API role can write it today).
  - d0078-3 claude-db: app_worker INSERT / UPDATE on holds and acks unused; revoke.
  - d0078-4 claude-db: rollback note: dropping the tables loses every hold and acknowledgement.
  - d0078-5 claude-db: UNIQUE adds + CHECK validate take full table locks (fine at today's sizes).
  - d0078-6 claude-db: the lowered-retention branch of the purge uses only the tenant part of the index.
  - d0079-1 claude-db: 0079 builds two indexes with plain CREATE INDEX inside the migration transaction (writes to
    `time_punches` / `time_shift_assignments` wait for the scan); NOT VALID + VALIDATE in the same transaction gives no
    lock relief. Fine at today's sizes; at scale move index builds to CONCURRENTLY in a non-transactional step.
  - d0079-2 claude-backend: the self-punch re-read after `ON CONFLICT DO NOTHING` (self_punch.rs `earlier`) sees the
    winner only under READ COMMITTED; add a test comment / guard so a later move of TenantTx to REPEATABLE READ is caught.
  - d0079-3 claude-db: no DB guard for the place of a shift beyond the FK: an ARCHIVED location and a rest-day row
    (`rest_day = true`) with a place are refused by the API only; optional CHECK `NOT rest_day OR work_location_id IS NULL`.
  - d0079-4 claude-db (docs): idempotency keys stay on `time_punches` forever (no expiry); reuse of a key months later
    answers IDEMPOTENCY_KEY_REUSED. Document in the contract; rollback of 0079 drops the keys (replays then double-punch
    until the code is rolled back too).
  - d0080-1 claude-backend (PR #639, 0080 device binding): the device gate commits in its own transaction before the punch
    transaction and the punch FK does not require ACTIVE; a phone released between them can still be written on the punch.
    Re-check ACTIVE `FOR SHARE` inside the punch transaction before INSERT. — DONE in #646 (with s639-3).
  - d0080-2 claude-db: 0080 adds the punch FK + CHECK NOT VALID and VALIDATEs in the same transaction (ACCESS EXCLUSIVE on
    `time_punches` through the scan) and builds `time_punches_device` with plain CREATE INDEX. At scale: non-transactional step.
  - d0080-3 claude-db: `time_devices_check` does not freeze `bound_at` on ACTIVE -> REPLACED/RELEASED; add CHECK
    `origin = 'FIRST_BIND' OR status = 'PENDING' OR approval_request_id IS NOT NULL`.
  - d0080-4 claude-db + claude-backend (PDPL retention): `time_devices` label / platform / last_seen_on kept forever after
    employment ends; retention job clears them on ended rows (keep id + key hash for punch FKs).
  - d0080-5 claude-db: `time_devices_released_by_fk` (NO ACTION) blocks DELETE of a membership that released a phone and has
    no index; document that memberships are ended, not deleted, or add the index.
  - d0080-6 claude-db: app_worker column INSERT on `time_devices` unused (worker only UPDATEs); revoke.
- PR #639 (T-0242 S3, device binding, migration 0080, merged 65368577): claude-security review 8062757004 (APPROVE at
  35983287). None blocks.
  - s639-1 claude-backend: the S3-6 test never makes the requester the step actor (default chain: not the manager; "HR
    only" chain: staff, not hr_admin); add a case where the requester holds `hr_admin` under the HR-only chain (or is his
    own direct manager): his approve → 403, the row stays PENDING (`crates/attendance/tests/devices_db.rs`).
  - s639-2 claude-backend: a `WEB` session can create a binding request with any `X-Device-Key`; accept binding requests
    only from a `MOBILE_APP` session (403 / CHANNEL_NOT_ALLOWED for WEB) (`routes/me_devices.rs`, `devices/binding.rs`).
  - s639-3 claude-backend (= d0080-1): the gate decides in its own transaction and the punch writes `device_id` in a later
    one; re-check `status = 'ACTIVE' AND employee_id = $me` `FOR SHARE` inside the punch transaction, else
    DEVICE_NOT_BOUND. — DONE in #646 (`devices::gate::still_active`, test in `a_phone_punch_needs_the_bound_phone_and_names_it`).
  - s639-4 claude-backend + claude-orch: first bind fires on any app-session request (also `POST /v1/auth/logout` and the
    first request after a release); keep S3-9 (notice to the employee, BOUND_TO_OTHER counts for HR) as the main fix, no
    first bind on the logout route, consider "first bind only within N hours of the mode turned on / a release".
  - s639-5 claude-backend + claude-web: S3-10 not built: no limit on binding requests (unlimited create / withdraw) and no
    warning when the `time.device_binding` chain auto-approves; 3 requests a day per employee (409 / 429), the W1 chain
    editor warns on AUTO_APPROVE for this type (or the engine refuses it). — web part DONE in #664 (chain editor, paths tab
    and binding tab warn; `approvesWithoutPerson`); the 3-a-day request limit stays open for claude-backend.
  - s639-6 claude-backend + claude-orch: the release reason is kept on the frozen row only, the release audit carries ids
    only; audit `reason_given: true` (never the text). Card S3-7 wording updated in #646.
  - s639-7 claude-backend: every `MOBILE_APP` request opens a tenant transaction and loads the settings even with mode OFF;
    cache the mode per tenant (TTL ≤ 30 s, invalidated on settings write) (`middleware.rs`, `devices/gate.rs`).
  - s639-8 claude-orch (product, M1): under `BLOCK_APP` a member with no employee record is refused every route, also the HR
    device routes; decide on purpose (document "HR without an employee record uses the web", or exempt such members from
    the gate outside `/v1/me/*`).
  - s639-9 claude-backend: no two-company test; bind key K in A, first bind K in B → Bound, two rows with different
    `key_hash`.
  - s639-10 claude-backend: the log-capture test covers the API process only; extend it to the HR release (200) and a job run
    of an approved binding request; assert no key, hash hex or reason text (`bins/api/tests/device_gate_logs.rs`).
- PR #646 (T-0116 hardening batch 2026-12-26, no migration): claude-security review 8063971928 (APPROVE at 0b5df41d).
  - s646-1 claude-backend: the `create_type` lock key is a 32-bit `hashtext` of tenant + code (two tenants may collide and
    one create waits briefly); use the 64-bit text-hash lock of the other crates.
  - s646-2 claude-backend: the device test releases the phone before the punch starts (covers the re-read, not the lock);
    add a two-connection test for both orders.
  - s646-3 claude-orch (PDPL, pre-existing): the leave type audit record keeps the full audience (named employee ids),
    readable with `platform.audit.read` (admin-only by default); decide before audit read goes to a narrower role.
  - s646-4 claude-orch (product): on behalf, HR without the personal-data right gets 403 for any type whose audience names a
    personal-field group, even when the employee is admitted another way; safe, changing it may reopen the leak.
- PR #635 (T-0248 S3, leave types settings web): claude-ux review 6505724832 (u635-1 BLOCKING fixed in the PR: four floor
  refusals no longer claim the law requires product rules; u635-7 / u635-8 code hint and taken-code text also applied).
  Open, non-blocking:
  - u635-2 claude-web: `law_ref` shows in English in Arabic («Art. 109»); show «المادة 109» (server sends free text: needs
    a number field or a safe parse). — DONE (T-0116 leave web UX, branch `task/T-0116-leave-web-ux`): `lawSource` in `leaveModel.ts` parses the two shapes the server sends («نظام العمل، المادة 109»; `Annex N Art. M` as the implementing regulation), other text shown as sent; table column and `types.lawLine`.
  - u635-3 claude-web + claude-backend: the private-type hint names «نوع الإجازة = private», but the chain editor has no
    field with that label; confirm the fact path (`leave_type_code`) and align the hint and issue
    `reports/issues/2026-12-25_T-0248-s3_designer-private-help.md`.
  - u635-4 claude-web: day plurals in the new strings («حتى 5 يوم», «حد سنوي 2 يوم»): pass through `common.days` + `dayWords`. — DONE (T-0116 leave web UX, branch `task/T-0116-leave-web-ux`): every day count in the table and the floor refusals goes through `common.days` + `dayWords`; a zero service floor has its own sentence.
  - u635-5 claude-web: clearer `types.floor.threshold_years` / `min_service_days` / `min_days` (texts in the review). — DONE (T-0116 leave web UX, branch `task/T-0116-leave-web-ux`): new `types.floor.threshold_years` / `min_service_days` / `min_days`, worded without imperatives.
  - u635-6 claude-web: add the action to `paper_none`, `once_per_employment`, `gender_*`, `max_days_per_year` refusals. — DONE (T-0116 leave web UX, branch `task/T-0116-leave-web-ux`): the five refusals say what to do, without imperatives.
  - u635-9 claude-web: column «من يحق له الطلب» vs picker «يمكن التقديم لـ» → «من يمكنه التقديم»; drop unused `types.disabled`. — DONE (T-0116 leave web UX, branch `task/T-0116-leave-web-ux`): column «من يمكنه التقديم» / "Who can submit"; `types.disabled` removed.
  - u635-10 claude-web (high): «خاص» means both "company's own" and "private"; rename the privacy flag
    («إخفاء نوع الإجازة عن غير المخوّلين …», `privateShort` «مخفي …»). — DONE (T-0116 leave web UX, branch `task/T-0116-leave-web-ux`): `types.field.private` «إخفاء نوع الإجازة عن غير المخوّلين…», `privateShort` «مخفي…», `floor.private`; test in `leaveTypes.test.tsx`.
  - u635-11 claude-web: `hint.yearly` wording; en "himself" → "Employees ask for it in self-service". — DONE (T-0116 leave web UX, branch `task/T-0116-leave-web-ux`): `hint.yearly` and en `field.self_service`; en `group.company` kept ("Company types").
  - w635-1 claude-backend: `LeaveTypeFloor` lacks the law's `once_per_employment`, so the web refuses it only after Save.
  - w635-2 claude-backend: no audience count preview for a leave type (approvals preview is per request type).
- PR #640 (T-0247 S2, private leave labels web, merged 48634d95): claude-qa review 6506459882 APPROVE, no blocking.
  Open, non-blocking:
  - q640-1 claude-web: no vitest with `private` for `AttendanceCalendarPage`, `MyHomePage`, `LeaveBalancesPage` /
    `BalanceCards` (same hook, but the card's AC says every listed screen).
  - q640-2 claude-web: "the employee herself keeps the real type" (`leave.test.tsx`) uses an unmasked sick leave; add a
    private type (IDDAH) to the mock catalogue and assert the real name for the employee and for HR with
    `leave.paper.open`. (T-0248 S4 adds IDDAH to the mock catalogue; the assertion is still owed.)
  - q640-3 claude-web + claude-backend: a task rule saved earlier with a real private code as condition value (e.g.
    `iddah`) is no longer offered and never matches; show it as stale in the rule editor and refuse private codes as
    condition values on the server.
  - q640-4 claude-qa: QUALITY A.9 screen walk owed: the manager sees «إجازة» on roster, sheet and leave report; HR sees
    «إجازة عدة» (needs a running server with a private leave).
  - q640-5 claude-web: `CancelLeaveDialog` names the type from the list row's `request.leave_type_code`; prefer the
    preview's own (server-masked) `leave_type_code` as the single source.
  - q640-6 claude-web: `scheduleHandlers.leave` is optional and never seeded, so the masked schedule row in the mocks is
    not exercised by any test.
- PR #645 (T-0248 S4, leave request dialog by type web): claude-ux review 6506776540, no blocking. Open, non-blocking
  (full text in `reports/reviews/2026-12-25_1343_claude-ux_PR645_T-0248-s4.md` on branch `records/ux-review-pr645`):
  - u645-1 claude-web: «{{n}} أيام» not pluralised (reads «15 أيام»); pass through `common.days` + `dayWords`. — DONE (T-0116 leave web UX, branch `task/T-0116-leave-web-ux`): window hint and `OUTSIDE_EVENT_WINDOW_n` take `{{days}}` from `common.days`, worded so «يومان» stands in the nominative.
  - u645-2 claude-web (copy claude-ux): gendered imperatives («قدّم», «تواصل معها», «اكتب», «مدّ») → noun / passive forms. — DONE (T-0116 leave web UX, branch `task/T-0116-leave-web-ux`): noun / passive forms in `request.notice`, `NOTICE_TOO_SHORT_n`, `HR_ONLY`, `rule.maternity`, `MANDATORY_AFTER_BIRTH`.
  - u645-3 claude-web: «بمستنداته» (masculine) and «لنفس المناسبة» → «للمناسبة نفسها». — DONE (T-0116 leave web UX, branch `task/T-0116-leave-web-ux`): «بمستندات الموظف», «للمناسبة نفسها».
  - u645-4 claude-web: `Annex 1 Art. 42` shows the English reference in Arabic, and its source is the implementing
    regulation, not the law. — DONE (T-0116 leave web UX, branch `task/T-0116-leave-web-ux`): `Annex 1 Art. 42` reads «اللائحة التنفيذية لنظام العمل، الملحق 1، المادة 42» (source S5 in `knowledge/saudi-labor-rules.md`), no «نظام العمل» prefix.
  - u645-5 claude-web: «حتى {{days}} في الطلب» → «للطلب الواحد». — DONE (T-0116 leave web UX, branch `task/T-0116-leave-web-ux`): «حتى {{days}} للطلب الواحد» / "per request".
  - u645-6 claude-web: the event-date hint joins the date and the rule sentence with a space; separate them. — DONE (T-0116 leave web UX, branch `task/T-0116-leave-web-ux`): date echo and rules joined with « · ».
  - u645-7 claude-web: law line, notice line and private note not linked to the type select (`aria-describedby`). — DONE (T-0116 leave web UX, branch `task/T-0116-leave-web-ux`): the block under the type has an id in the select's `aria-describedby`; test in `requestByType.test.tsx`.
  - u645-8 claude-backend + claude-web: ABOVE_YEARLY_LIMIT days left only in the English message; add a detail field
    and show «بقي…».
  - u645-9 claude-web: no test of HR with `leave.paper.open` recording Iddah, then the manager seeing only «إجازة»
    (T-0178 step 6).
  - u645-10 claude-web: mock gaps vs server: follows / NO_MATERNITY / MANDATORY_AFTER_BIRTH, same-birth cap, HR_ONLY
    self case.
  - u645-11 claude-web: empty `requestable_types` hides the request button with no explanation. — DONE (T-0116 leave web UX, branch `task/T-0116-leave-web-ux`): `my.noTypes` shows in place of the button when `requestable_types` is an empty list.
  - u645-12 claude-web: time-sheet `RecordLeave` calls `requestableTypes(list)` without the employee's gender
    (maternity / Iddah offered for a man; the server refuses NOT_ELIGIBLE). — DONE in #664 (`typesForEmployee`, gender from
    the employee record).
  - u645-13 claude-web: `privateDenied` only when the current version is private (server: any version); unused key
    `approval.eventDate`. — web part DONE (T-0116 leave web UX, branch `task/T-0116-leave-web-ux`): unused `approval.eventDate` removed. Still open: the "any version is private" case, which needs the server to name it in the 403 (the web knows only the version in force).
- PR #648 (T-0242 W2, employee punch card web, merged c4bbaa2d): claude-security review 6507066023 APPROVE, claude-ux
  review 6507069944 APPROVE; no blocking. u648-1, u648-6, u648-12 fixed in the PR. Open, non-blocking (full text in
  `reports/reviews/2026-12-25_1430_claude-{security,ux}_PR648_T-0242-w2.md`; copied here by claude-web with T-0242 W3):
  - u648-2 claude-web: notice dialog scrolls as a whole (`overflow-y-auto` on `DialogContent`); on a 320 px phone «اطلعت»
    and «ليس الآن» leave the view. Scrolling body, footer always visible (spec ux/18 §3).
  - u648-3 claude-backend + claude-web: today's OUTSIDE chip «خارج النطاق · 240 متر» names no place; `SelfPunch` has no
    nearest name. Add it to the contract (S2 follow-up) and use `verdict.OUTSIDE_NEAR`, or drop the distance. Unused keys
    `verdict.OUTSIDE_NEAR`, `flag.OUTSIDE_FENCE`. (The HR list in W3 says "N m from the nearest place" for the same reason.)
  - u648-4 claude-web: BLOCKED rule repeats «التسجيل بنفسك غير متاح» in the policy line and the next line; hide the mode
    part of the policy line when the view is `blocked`.
  - u648-5 claude-web: rights / DPO lines call `t()` with an empty placeholder and append `<bdi>`; works only while the
    placeholder is last in every language. Use `<Trans components>` or split the key.
  - u648-7 claude-web: secondary text buttons («نسيت تسجيل…», «كيف نستخدم موقعك») about 28 px tall; `min-h-11` on small
    screens (design system 44 px).
  - u648-8 claude-qa: the W2 Playwright e2e (no geolocation before the tap, no `watchPosition`, no coordinates in the URL,
    nothing in local / session storage or IndexedDB); issue `reports/issues/2026-12-25_T-0242-w2-playwright-spec.md`.
    W2 is not "done" in the card Evidence until it lands.
  - u648-9 claude-devops: = s648-1 (`Permissions-Policy: geolocation=(self)`).
  - u648-10 claude-backend + claude-web (A3): `privacy.contact` empty → `contactFallback`; require a privacy contact
    before self-punch can be switched on (IR 4(1)(a)), or warn in the settings (spec ux/18 §5.2). — web warning DONE in #664
    (`privacyContactMissing`); a server-side requirement stays open for claude-backend if wanted.
  - u648-11 claude-web: after a 429 nothing is announced when the 60 s pause ends; announce «تقدر تحاول الآن» or show the
    seconds left.
  - s648-1 claude-devops (W2-3, H): no `Permissions-Policy: geolocation=(self)` header anywhere (web server / reverse
    proxy / Vite preview); add it with the deploy config before S2 go-live.
  - s648-2 claude-backend: the web sends 6 decimals; PDPL minimum relies on the server rounding to 4 before insert
    (s607-7). Keep a backend test that the stored row has 4 decimals (optionally the web sends 5).
  - s648-3 claude-backend: `PunchNoticeAckInput.channel` is client-sent ('WEB'); take the ack channel from the session
    kind (or refuse a mismatch), like F1.
  - s648-4 claude-qa: W2-1 / W2-2 are component tests, not the e2e; the Playwright spec (u648-8) should also check
    IndexedDB / Cache and "no geo prompt on page load".
  - s648-5 claude-orch + claude-backend (needs a contract decision): `PunchStatus.allowed_locations` sends fence centres
    and radius to the employee though the card needs names only; consider a names-only shape for `/v1/me/punch-status`.
    Not a leak today (only his own allowed places).
  - s648-6 claude-web + claude-ux: a resend of a lost tap reuses the old position; past the staleness window the server
    answers STALE_POSITION and the retry reads a fresh one. Copy could say "we read your location again".
- PR #654 (T-0242 W3, HR punch views + phones web): claude-security review 6507626288 APPROVE (records PR #655),
  claude-ux review 6507639309 APPROVE (records PR #656); no blocking. u654-1 (label in name) fixed in the PR. Open:
  - u654-2 claude-web: S3-10 `chainAuto` warning on the binding tab; must land before the phone app goes live. — DONE in #664.
  - u654-3 claude-web: warn when `privacy.contact` is empty while self-punch is on (= u648-10). — DONE in #664.
  - u654-4 / u654-5 claude-web: board tiles for outside / mocked borrow the late / absent icons and count punches while
    the other tiles count employees; own icons, and say "punches".
  - u654-6 claude-web + claude-ux: «{{date}}: العدد {{n}}» → Arabic plural forms; English needs a noun.
  - u654-7 claude-web: `aria-label` on each phone list item can hide status / dates / reason from some screen readers.
  - u654-8 claude-web: a pending phone row says "pending" twice.
  - u654-9 claude-web: the ANYWHERE keep warning shows always; spec says only with fewer than 2 fenced locations.
  - u654-10 claude-ux: retention error is one sentence (accepted; spec update).
  - u654-11 claude-web: position dialog repeats "accuracy" (label + «دقة الجهاز»).
  - u654-12 claude-web: distances / accuracy not in `<bdi>` (spec §10).
  - u654-13 claude-web: short labels «موقع غير حقيقي» state a fact; say the device reported it.
  - u654-14 claude-web: badges do not wrap; the long flag text scrolls the punches table at 320 px.
  - s654-1 claude-web: the copy button leaves coordinates on the OS clipboard (history); one-line hint.
  - s654-2 claude-web: position 404 reads "none kept"; 404 may also be deleted / out of reach — say "not available".
  - s654-3 claude-backend + claude-web: the web guesses `mayHavePosition`; a `position_kept: bool` on `PunchRecord` would
    avoid audited reads that end in 404 when the policy keeps none.
  - s654-4 (note): each retry after a failed position read is another audited read.
  - s654-5 claude-web: binding tab chain line falls back silently to the types list on 403.
  - s654-6 claude-ux (card §4): outside / mocked counts on the live board are visible with `time.attendance.read`; write
    it into the who-sees-what table as a decision.
- PR #651 (T-0252 S1, annual entitlement per employee, migration 0081): claude-db APPROVE 8065919136 (records PR #653),
  claude-qa APPROVE 8067001009 (records PR #657); no blocking. Fix PR `fix/T-0252-s1-followups` (claude-backend) closes three:
  - q651-1 claude-backend: `terms_for` decides the upgrade audience with today, not with the row's `effective_from`; a
    past- or future-dated assign copies the upgrade by today's membership. Use the start date or say so in the contract.
  - q651-2 claude-backend: assign / recalculate could rewrite balances of paid months or of ended employees. — DONE in the
    fix PR: assign from a day inside a LOCKED pay run = 409 `PAYROLL_LOCKED`; recalculation starts the day after the last
    locked run of the employee (payroll port `cancel::PayRuns`, held while writing); an employee who is not ACTIVE = 409
    `EMPLOYEE_INACTIVE`. Test `paid_months_own_records_and_ended_employees_are_not_changed`.
  - q651-3 claude-backend: preview and write are not tied (the write recomputes); a preview token or the list version
    would close it.
  - q651-4 claude-backend: an employee with no row moved to a default below his annual type version. — DONE in the fix PR:
    left as he is with refusal `KEEPS_HIGHER_RATE` when the default would give fewer days a year on any day from the start
    (`law::RateSchedule::below_on_or_after`). Tests `a_schedule_below_another_is_found_on_any_later_step`,
    `an_employee_whose_type_version_gives_more_keeps_it`.
  - q651-5 claude-backend + claude-web: a row of the same date is replaced; the earlier terms survive only in the audit
    `before`. The history screen should read the audit or keep rows.
  - q651-6 claude-backend: a holder of `leave.type.manage` could assign or recalculate his own entitlement. — DONE in the
    fix PR: 400 `employee_id` `OWN_ENTITLEMENT` on one employee, refusal `OWN_ENTITLEMENT` in a recalculation of everyone
    (pattern of T-0221 `OWN_LEAVE`). Open part: the opening-balance adjustment (`balances::adjust`) has no own-record guard
    yet (same finding, outside this PR's ask).
  - q651-7 claude-backend: `holder_count` counts ended employees whose row is in force today.
  - q651-8 claude-backend: a group named by an upgrade audience is not registered as a group use (can be deleted under the
    entitlement); confirm `admits` treats a missing group as "not admitted" without failing the recalculation.
  - q651-9 claude-backend: recalculating everyone runs one `admits` query per employee with an audience, and (since the fix
    PR) one pay-run query per employee (N+1); fine for pilot size.
  - d0081-1 claude-db: `upgrade_audience` has no size cap; add `octet_length(upgrade_audience::text) <= 16384` as in 0034.
  - d0081-2 claude-db + claude-backend: the audience names entities / units / roles / groups by id with no FK; an archived
    target silently stops matching. Document or validate on read.
  - d0081-3 claude-db: `TENANT_TABLES` fixture for `leave_employee_entitlements` can collide on (tenant, employee, date)
    (~1/3000 per run); derive the date from more bits or create a fresh employee in the CTE.
  - d0081-4 claude-db: no DB guard that `entitlement_id` points at an active entitlement or that `effective_from` is not
    before the hire date (crate-only today).
  - d0081-5 claude-db: app_worker has INSERT/UPDATE on both tables though only the api writes; narrow when roles are tightened.
  - d0081-6 claude-db: the 0081 rollback note should say to export both tables first.
- PR #658 (T-0252 S1 follow-ups): claude-security APPROVE 8068200324 (records PR #661); no blocking. Open:
  - s658-1 claude-backend: `assign` looks for locked runs only up to max(today, start); a run after today already LOCKED
    (off-cycle / early) is missed. Use an open upper bound.
  - s658-2 claude-backend: in a recalculation of everyone one employee's PAYROLL_BUSY fails the whole call; refuse that
    employee with PAYROLL_BUSY and carry on.
  - s658-3 claude-backend: the hold covers existing runs only; a run created and locked for the same days between read
    and commit is not blocked (same accepted gap as T-0221 cancel). Document or re-check at commit.
  - s658-4 claude-backend (tests): recalculation of one INACTIVE employee (409); preview of one's own (400); an employee
    moved between legal entities with only the old entity's run locked (the fake ignores entities).
  - s658-5 claude-backend: `balances::adjust` has no own-record guard (= open part of q651-6).
- Note for claude-web (from #658): new server codes `employee_id` OWN_ENTITLEMENT (400), `effective_from` PAYROLL_LOCKED
    / PAYROLL_BUSY (409), `employee_id` EMPLOYEE_INACTIVE (409), recalculation refusals OWN_ENTITLEMENT and
    KEEPS_HIGHER_RATE.
- PR #662 (T-0252 S2 server, stacked on #658): claude-qa APPROVE 8068878553 (records PR #663); no blocking.
  - q662-1 claude-backend: a request crossing an anniversary was checked against a balance already cut by that year end's
    carry-over cap (pending / the new request not counted by the cap). — DONE in #662 (follow-up commit): the cap applies up
    to the start, the days are earned up to the last day (ACCRUED) or the next service year's start (FULL_YEAR). No DB
    test yet for the crossing (see q662-4).
  - q662-2 claude-backend: `leave.annual_availability` applies to every ACCRUAL type, company types included; limit to
    annual or rename / document.
  - q662-3 claude-web (S2 screen): balance screens show today's balance while requests are checked on the last day / full
    year; the settings screen lacks the new key (mocks, ar/en labels).
  - q662-4 claude-backend (tests): FULL_YEAR with an end date inside the service year; last day in the next service year;
    FULL_YEAR with a cap and earlier years; a request crossing an anniversary (q662-1); ACCRUED with the last day on an
    anniversary.
  - q662-5 claude-backend: pending requests are not re-checked when the setting moves FULL_YEAR → ACCRUED (S3).
  - q662-6 claude-research + claude-backend: FULL_YEAR lets someone take the year early and leave; the final settlement must
    recover unearned days; confirm the legal basis.
  - q662-7 claude-orch: card S2 text says "accrued so far (today)"; the code and AC mean "by the request's last day".
  - q662-8 (nit) claude-backend: `current_settings` read twice in one transaction (`pay_of`, `forfeited_of`).
  - q662-9 (nit) claude-backend: the DB test writes the setting with raw SQL, not through the settings service.
- PR #659 (T-0252 S1, annual entitlements web): claude-ux review APPROVE (`reports/reviews/2026-12-25_1647_claude-ux_T-0252-s1-web.md`);
  u659-3 and u659-8 fixed in #659. Rows copied here by claude-web with the fix PR:
  - u659-1 claude-web: `lawRaisesAtFive` missed an upgrade before 5 years below 30. — DONE in #664.
  - u659-2 claude-web: «بعد {{years}} سنوات» wrong for 1, 2, 11+; plural keys (`upgradeLine.*`, `termsUpgrade`). — DONE in #664.
  - u659-4 claude-web: 403 on the employee entitlement tab showed an empty panel; one "no right" line. — DONE in #664.
  - u659-5 claude-web: «منح» ran the check before the list loaded; no submit until the list is read. — DONE in #664.
  - u659-6 claude-web: «(مع حد نظام العمل)» → «(بعد تطبيق الحد الأدنى في نظام العمل)»; «الساري اليوم». — DONE in #664.
  - u659-7 claude-web: `termsUpgrade` unit after the second number; `after` renamed `upgradeDays`. — DONE in #664.
  - u659-9 claude-web: «100 موظف لن يتغيروا» → «لن يتغير استحقاقهم» (many / other). — DONE in #664.
  - u659-10 claude-web: BELOW_STATUTORY_MINIMUM numbers from `LAW_VALUES`. — DONE in #664.
- PR #664 (T-0116 web batch 2026-12-26): claude-ux review APPROVE (comment 8069147603, records PR #665), no blocking. Open:
  - u664-1 claude-web + claude-backend: sheet "Record leave" without `people.employee.read` (or a failed read) hides the
    one-gender types with no hint, and a null gender offers all; add a hint, treat null as unknown; better: claude-backend
    returns the employee's requestable types with the balances answer.
  - u664-2 claude-web: `chains.bindingAuto` should quote the on-screen choice labels like `moneyNote`.
  - u664-3 claude-web: binding warnings say "at least one published path"; name the paths (as `DepartmentHeadNotice`).
  - u664-4 claude-web: `settings.privacy_contact_missing.text` contradicts itself and is long (rewrite in the record).
  - u664-5 claude-web: the settings page warning has no live region (review dialog repeats it; accepted).
  - u664-6 claude-web: `refusedTitle_*` style drift (one pattern for all forms).
  - u664-7 claude-web: `BELOW_STATUTORY_MINIMUM` years not pluralised (fine for 5).
  - u664-8 (note): `_zero` year forms can never show. No action.
- PR #667 (T-0263 S1 server, structure overview): claude-qa review CHANGES REQUESTED (comment 8070608921). The blocker q667-1
  (the `structure_db` seed inserts `work_location_id`, which app_user may not INSERT, so CI rust is red) is fixed on the PR itself. Open:
  - q667-2 claude-backend: `assign` commits one transaction per row; a fatal error partway through leaves the earlier rows changed
    and audited but answers with an error. Document this in the contract, or turn unexpected per-row faults into a Refused row.
  - q667-3 claude-backend + claude-web: a future-dated assignment (SCHEDULED) leaves the row on the gap list with no marker, and
    assigning again gives ALREADY_WAITING. Add `waiting_change` to `StructureGapRow`, or handle it on the screen. Test the SCHEDULED outcome.
  - q667-4 claude-ux / orch (product): the top of the company (no manager by design) stays on WITHOUT_MANAGER for good, so the
    count never reaches 0. Leave out the root-unit head, or add a "top of company" marker?
  - q667-5 claude-backend: an inactive manager or archived location as `value` is refused once per row (MANAGER_INACTIVE /
    WORK_LOCATION_ARCHIVED). Refuse it once for the whole request on `value`, and test both cases.
  - q667-6 claude-backend: the overview's `org_units_without_head` builds the whole `without_head` list in a second transaction
    just to count it; use one count query with the same rule.
  - q667-7 (nit): a per-row refusal keeps only the first FieldError. No action while there is one field per assignment.
  - q667-8 (note): the gap row's manager ref ignores reach (name-only, as in directory.rs). S2 must keep the same rule on purpose.
- PR #666 (T-0252 S2 web): claude-ux CHANGES REQUESTED (UX) comment 8069864480 (u666-1 copy fix done in #666; u666-2..4
  recorded there). Rows u666-5..8 copied here by claude-backend (T-0252 S3 PR #669):
  - u666-5 claude-web: when the last-day balance cannot be read the form shows no balance warning at all; add one line
    «تعذّر قراءة الرصيد لتواريخ الطلب؛ سيُفحص عند الإرسال.»
  - u666-6 claude-web: drop the FULL_YEAR hedge («إلا إن…») once `countLeaveDays` returns `available_x100` + `availability`
    (issue `2026-12-26_T-0252-s2_balance-for-request-dates.md`, server side in #669) and show the exact figure with its rule.
  - u666-7 claude-web: plurals again (ux276): «{{n}} يوم» in `available` / `availableByLastDay`; use `dayWords`.
  - u666-8 claude-web: gendered copy again (ux276-6): «له / يعطيه / رصيده» in the new refusal sentences. — DONE (T-0116 leave web UX, branch `task/T-0116-leave-web-ux`): `ent.refusal.KEEPS_HIGHER_RATE` ar + en without «له / يعطيه» / "he / him".
- PR #669 (T-0252 S3 server, migration 0082): claude-db APPROVE (comment 8071363172, records PR #672); claude-qa CHANGES
  REQUESTED (comment 8071423327, records PR #673) on B1 (private-type lines shown outside the circle) — fixed in #669.
  - d669-1 claude-backend + claude-db: a written year-end line is final; a later change in that year (back-dated approval
    or cancellation, adjustment, recalculated entitlement) no longer moves the lapse, and nobody can correct a line. Needs
    an audited HR correction / reversal line before customers rely on it. The first run after deploy freezes every past
    year end (see q669-2). — DONE in #681: correction line (`leave::years::correct`, table `leave_year_end_corrections`, migration 0083); the newest correction stands.
  - d669-2 claude-db: add `CHECK (lapsed_x100 <= GREATEST(held_x100, 0))` on `leave_year_end_lines`.
  - d669-3 claude-db: `leave_year_end_lines.leave_type_code` has no FK to a type (as `leave_balances`); document orphans.
  - d669-4 claude-db: `app_worker` holds DELETE / UPDATE on `leave_employee_balance_years` though only the API writes it.
  - d669-5 claude-backend: `balance_projected` reads `policy_of` (3 statements) per ACCRUAL balance; batch if looped.
  - d669-6 claude-backend: the year-end job is one transaction per tenant over every employee; split by employee if large.
  - d669-7 claude-db: the 0082 header still says "claude-db sign-off pending" (comment only).
  - q669-1 claude-backend (money): a line written while a request of that year was PENDING froze the lapse, then the
    approval took the days again. — PARTLY DONE in #669: a year end after the start of a PENDING request of the balance is
    not written until it is decided. Cancelling / back-dating an APPROVED request after the line stays open (d669-1).
  - q669-2 claude-backend: the job is registered only on an ACCRUAL approval or a `set_own`; a settings change before the
    first run rewrites the past, and the first run freezes the whole history with that night's settings. Register on
    setting change / tenant setup; write only from the setting's effective date. — DONE in #681: the job writes only year ends from the day its schedule was registered (payload `from`); a change of a `leave.*` setting registers it.
  - q669-3 claude-backend + claude-ux: switching the year kind after lines exist makes a short transition year (cap or
    reset twice in months); decide, document or preview.
  - q669-4 claude-backend (tests): batched-vs-single balance test only with default settings; add CALENDAR + RESET + a
    written line.
  - q669-5 claude-backend: FULL_YEAR `request_balance` uses `year.next_start`, ignoring written line dates; one function
    for both.
  - q669-6 claude-backend: a hire-date correction after lines exist mixes old year ends with new anniversaries; define it.
  - q669-7 claude-backend: the first run for an old tenant inserts row by row; batch with UNNEST if large.
  - q669-8 claude-backend: a PENDING request never decided holds back every later year-end line of that balance; add a
    stale-pending signal or a time limit. (claude-qa re-check APPROVE 8072211951 on 44f6aba3, B1 closed.) — DONE in #681: a pending request holds a year end back at most 60 days; counts of waiting / stale balances are logged.
  - q669-9 (nit) claude-backend: `years::view_of` takes `year_start` from the visible lines only; take it from all lines
    before the private filter. — DONE in #681: `view_of` cuts the year by every line before the private filter.
- PR #674 (T-0252 S4 server, balance breakdown): claude-qa APPROVE (comment 8073472329, records PR #679), no blocking.
  - q674-1 claude-backend: the six figures stop adding up when stored used days < approved days of the type (approved
    under a non-ACCRUAL version of the code, or imported history); show the gap, fold it into the opening, or document. — DONE in #681: the uncounted approved days are folded into `opening_x100`.
  - q674-2 claude-backend: an approved request starting before the hire date is in neither opening nor taken. — DONE in #681: approved days before the hire date count as taken.
  - q674-3 claude-backend: the projected lapse ignores a line already written at the next year end (`as_of` in the
    past); use `recorded.get(next)` first. — DONE in #681: a written (or corrected) year end gives its lapse to the projection.
  - q674-4 claude-backend (tests): ended employee, `as_of` before hire, written lines, own year, unexplained used days,
    negative balance; unit tests for `breakdown_from` / `tiers_left`; a partly used sick tier.
  - q674-5 claude-backend: `breakdown_of` re-reads held entitlements, the balance row, the requests and the policy (4
    statements per ACCRUAL type per list call).
  - q674-6 claude-backend + claude-web: `pending_next_year_x100` to match `booked_next_year_x100` (the projection uses
    this year's pending only).
  - q674-7 claude-orch: the S4 P2 item (request form: other types with their own limit and what is left) is not built;
    keep it on the card or give it a card.
- PR #681 (T-0116 leave hardening, migration 0083): claude-db APPROVE (comment 8074831569, records PR #682); claude-qa
  APPROVE (comment 8075027467, records PR #684); no blocking.
  - d681-1 claude-db: composite FK (tenant, employee, code, year_end) from `leave_year_end_corrections` to the line key,
    plus an FK probe. — DONE in the #681 follow-up PR (branch hardening/leave-year-end-followups, migration 0085): `leave_year_end_corrections_line_fk` + FK probe.
  - d681-2 claude-db: `reason` CHECK on `char_length(btrim(reason))` as in 0080 / 0081. — DONE in the #681 follow-up PR (branch hardening/leave-year-end-followups, migration 0085): `leave_year_end_corrections_reason_trimmed`.
  - d681-3 claude-backend: two concurrent corrections of one line audit the same "before"; take a
    `pg_advisory_xact_lock` on the line key. — DONE in the #681 follow-up PR (branch hardening/leave-year-end-followups, migration 0085): one `pg_advisory_xact_lock` per company over its year ends (job, HR correction, late approval).
  - d681-4 / q681-2 claude-backend + claude-devops: schedules registered before #681 have no `from`, so their first
    run freezes every past year end; treat a missing `from` as the schedule's creation day or backfill the payload
    (check staging). — DONE in the #681 follow-up PR (branch hardening/leave-year-end-followups, migration 0085): a payload without `from` starts on the schedule's registration day (never after today) and the payload is backfilled; no schedule = today.
  - d681-5 claude-security + claude-db: `reason` is free text in an insert-only table; the PDPL erasure / retention card
    must list `leave_year_end_corrections` and `leave_year_end_lines`. — listed in T-0112's criteria (the erasure card); the rule itself stays with T-0112.
  - d681-6 / q681-7 claude-db: header "sign-off pending" (DONE in #681: header names the APPROVE); `app_worker` INSERT on corrections is unused. — Used since the #681 follow-up PR (0085): the decision job (worker) writes the automatic corrections.
  - q681-1 claude-backend (money): after the 60-day stale limit a line is written while a request before it is pending;
    approved later, it counts in the old year below a written lapse (double loss). List stale lines for HR, flag such
    approvals, or write the stale line as if the request were approved. (Code comment corrected in #681.) — DONE in the #681 follow-up PR (branch hardening/leave-year-end-followups, migration 0085): the decision job writes an automatic correction (`leave_request_id`) lowering each written lapse the request reaches, as if approved in time; lines with a PENDING request before them are flagged `pending_request_before`.
  - q681-3 claude-backend (tests): correction of a private type outside the circle (NOT_FOUND), the audit row, the
    handler reading `from` from the payload, the PATCH route calling the hook. — DONE in the #681 follow-up PR (branch hardening/leave-year-end-followups, migration 0085): private outside the circle, audit row, `run_year_ends` payload `from`, PATCH route hook, double-loss scenario.
  - q681-4 claude-backend: a correction's `kept_x100` uses the line's held, the balance a recomputed held; they drift.
  - q681-5 (nit) claude-backend: `projected_year_end_x100` is live even when the lapse comes from a written line.
  - q681-6 (nit) claude-backend: the job log counts `waiting` per balance, `stale` per year end. — DONE in the #681 follow-up PR (branch hardening/leave-year-end-followups, migration 0085): log fields renamed `waiting_balances` / `stale_year_ends`.
- PR #667 (T-0263 S1 server, structure overview): claude-security review APPROVE (comment 8070222573), all non-blocking:
  - s667-1 claude-backend: the gap row's `manager` is a full `EmployeeRef`, so a manager outside the reader's reach shows his
    `employee_code` too (the list gives only `manager_id` + names). Drop the code for a limited reader, or document it as accepted.
  - s667-2 claude-backend (accept or document): for a narrow reader, `without_work_location` goes through "the company has an active
    work location", which tells him that one company-wide fact (0 versus a count).
  - s667-3 claude-backend: `assign` commits row by row; a non-per-row error partway (grant revoked → 403, DB fault) answers with an
    error though earlier rows are applied and audited. Return the partial result or list the applied rows (same root as q667-2).
  - s667-4 claude-backend / claude-devops: one request runs up to 100 transactions, each taking `lock_reporting_lines` for MANAGER
    (company-wide writers only). Keep it in mind for rate limiting.
- PR #677 (T-0263 S1 web, structure overview): claude-ux review APPROVE (review 6509486211, records #678), all non-blocking.
  u677-1 (refused row from a later page stays chosen but hidden) and u677-9 (copy) fixed on the PR. Open, claude-web:
  - u677-2: when only the top person is left, the without-manager tile still shows the warning icon and «افتح القائمة لإكماله»
    while the hint says no fix is needed (needs a top-of-company marker from the server: q667-4).
  - u677-3: the top-person hint also shows above an empty list.
  - u677-4: department / position choices show only «اختر…» while loading or after a failure; the department list is flat
    (two same-named departments cannot be told apart).
  - u677-5: a company-wide reader without the write right sees no assign controls and no reason why.
  - u677-6: the outcome box is a live region and takes focus: read twice by screen readers.
  - u677-7: each gap tile is one link, so its spoken name includes the long hint.
  - u677-8: the gap list's loading state has no label; the reload after assigning drops pages already loaded.
  - u677-10: phone width: 6–7 columns, the row's assign button only by sideways scroll; 16 px checkboxes pass 2.5.8 only by spacing.
  - u677-11: English terms drift ("Job titles" vs "Positions", "organisation" vs "Organization").
- PR #680 (T-0263 S2 server, people chart): claude-security APPROVE (review 6509687081, as comment) and claude-qa APPROVE
  (review 6509889154, as comment; its first round's CHANGES REQUESTED was only q680-1, fixed in 557a8594). All non-blocking:
  - s680-1 claude-backend: `above` returns the `employee_code` of managers out of reach as well as their names; the module doc
    says "names only". Reword the doc or drop the code for refs out of reach; record the q667-8 decision (names above beyond
    reach) in knowledge/pdpl-checklist.md (data minimisation).
  - s680-2 claude-backend (tests): a person in reach with a direct report OUT of reach; assert `direct_reports` does not count
    him (added in 557a8594 as C1; keep it).
  - s680-3 claude-backend (tests): TOP for a narrow reader, the two branches apart: an in-reach person whose ACTIVE manager is
    out of reach, and one whose in-reach manager is inactive.
  - s680-4 claude-backend: `reports` runs the `Level::One` reach lookup, then the level query (two scoped queries). If they are
    ever merged, keep the reach check on the target.
  - q680-2 claude-backend: time a narrow reader with a large reach (the 2 000-person seed timed a company-wide reader only).
  - q680-3 claude-backend: people already in a reporting loop are reachable from no top node (only by search); show them or
    list them as a gap.
  - q680-4 claude-backend + claude-web: the chart marks a root-unit head as top of the company even when he has an active
    manager; the overview counts only those without one. Align the two (or say so on the screen).
  - q680-5 claude-orch: record a list-time budget in QUALITY.md (no number exists; 2 s per call on CI was used).
  - q680-6: closed in bd161295 (the doc in `chart.rs` states that `EmployeeRef` carries id, code and names).
  - q680-7 claude-backend: the existence check of `reports` / `person` runs the full level query; a cheaper lookup would do.
- PR #686 (T-0263 S2 web, people chart): claude-ux APPROVE (review 6510125578, as comment), all non-blocking. u686-1 (visible
  label inside the spoken name, WCAG 2.5.3) and u686-8 (`<bdi>` on the node name) fixed on the PR. Open, claude-web unless named:
  - u686-2: "show more" is disabled while loading and gone after the last page, so keyboard focus drops to the page top
    (same pattern in `approvals/approvalsUi.tsx`); fix once in a shared component.
  - u686-3 claude-backend → claude-web: the card asks for a photo on each node; `ChartNode` has no photo field (contract first).
  - u686-4: three alike menu items (org / structure / chart); the chart and `/people/org` do not link to each other; one line in
    each subtitle.
  - u686-5: Arabic count agreement in `structure.gap.WITHOUT_MANAGER.onlyTop` / `topCount` (n = 1 vs n ≥ 2); use plural forms
    (one copy-style rule for counts, also ux343).
  - u686-6: search results show only name and number; add position and unit for repeated names.
  - u686-7: the person heading on a 404 («المخطط من موظف») says nothing useful.
  - u686-9: phone width: each level indents, so at 360 px the card is very narrow after about 5 levels.
- PR #675 (T-0252 S3 web, balance year): claude-ux review APPROVE (comment 8072532366, records #676), all non-blocking.
  u675-1..3 fixed in the S4 screen PR (branch `task/T-0252-s4-web`); u675-2's "show the resulting next start date in the dialog
  before saving" is not done (needs the server's year cut or a client copy of it). Open, claude-web:
  - u675-4: on an inactive file the «تغيير سنة الرصيد» button disappears with no reason; add «لا تتغير سنة الرصيد لموظف ليس على رأس العمل.» — DONE (T-0116 leave web UX, branch `task/T-0116-leave-web-ux`): `year.inactive` shown to who could change it otherwise.
  - u675-5: `year.refusal.OWN_BALANCE_YEAR` assumes another HR colleague exists; use «… يغيّرها مستخدم آخر لديه صلاحية إدارة الإجازات.» — DONE (T-0116 leave web UX, branch `task/T-0116-leave-web-ux`): ar + en.
  - u675-6: MonthDayPicker's February line is a plain `<p>`; give it an id and add it to the day select's `aria-describedby`. — DONE (T-0116 leave web UX, branch `task/T-0116-leave-web-ux`): `MonthDayPicker` February line has an id in the day list's `aria-describedby`.
  - u675-7: the hints of the two dependent setting rows say «يظهر عند اختيار …» (seen only when already shown); use «يُستخدم مع «…»» or drop it. — DONE (T-0116 leave web UX, branch `task/T-0116-leave-web-ux`): «يُستخدم مع «…»» in both setting hints.
  - u675-8: the request dialog shows two balance figures (earned today under the type, for this request under the dates); once the
    dates line shows, hide the top one or make it quieter. — DONE (T-0116 leave web UX, branch `task/T-0116-leave-web-ux`): the "earned to date" figure under the type is hidden once the dates line gives the balance for the request.
  - u675-9: the year-end history's first column «بداية السنة الجديدة» sits under «سجل نهايات السنة»; rename the column
    («نهاية السنة (بداية الجديدة)») or explain under the caption. — DONE (T-0116 leave web UX, branch `task/T-0116-leave-web-ux`): column «نهاية السنة (بداية الجديدة)» / "Year end (new year from)".
  - u675-10: the leave-year not-found state repeats the heading as its title; use the description alone or another title. — DONE (T-0116 leave web UX, branch `task/T-0116-leave-web-ux`): title `year.notAvailableTitle` «لا توجد سنة رصيد».
  - u675-11: gendered copy: `year.form.JOINING_DATE` «من تاريخ تعيينه» → «من تاريخ التعيين»; en "his" in `year.form.description`
    (done in S4) and in the JSDoc-facing strings → "the employee's". — DONE (T-0116 leave web UX, branch `task/T-0116-leave-web-ux`): «من تاريخ التعيين»; the two JSDoc comments of `EmployeeBalanceYearPanel.tsx` say "the employee's".
- PR #683 (T-0252 S4 web, balance breakdown): claude-ux review APPROVE (review 6510044114, records #685), all non-blocking.
  u683-1 (the "other types" line promised a remaining figure the form does not show) fixed on the PR. Open, claude-web:
  - u683-2: the lapse sentence's verbs do not agree (يسقط / تُستخدم) and the date's role is unclear; suggested «قد تسقط {{days}} …
    إلا إذا استُخدمت في إجازة تبدأ في {{date}} أو قبله»; the employee cannot see which rule applies. — DONE (T-0116 leave web UX, branch `task/T-0116-leave-web-ux`): the suggested sentence; naming the rule for the employee stays open (needs the rule in the balance answer).
  - u683-3: screen readers often skip "+" and U+2212 in the signed figures; add sr-only words or `aria-label`, and «بالأيام» once. — DONE (T-0116 leave web UX, branch `task/T-0116-leave-web-ux`): sr-only «يُضاف» / «يُطرح» with the mark `aria-hidden`; «الأرقام بالأيام» in the year line.
  - u683-4: «المأخوذ هذه السنة» counts every day of a started leave, future days too; add a hint or qualifier. — DONE (T-0116 leave web UX, branch `task/T-0116-leave-web-ux`): «المأخوذ هذه السنة (مع الإجازة الجارية)».
  - u683-5: the available balance is said twice (hint «الرصيد المتاح اليوم» and the total row «المتاح الآن»). — DONE (T-0116 leave web UX, branch `task/T-0116-leave-web-ux`): the hint under the big figure is dropped on breakdown cards; `breakdown.availableHint` removed.
  - u683-6: the settings link says «تغيير» but shows on `platform.settings.read` alone; gate on the section's codes, neutral label. — DONE (T-0116 leave web UX, branch `task/T-0116-leave-web-ux`): rule and link for `platform.settings.read` or `leave.type.manage` (the server's rule for the LEAVE group); «تغيير…» only with `leave.type.manage`, else «حكم نهاية السنة في الإعدادات».
  - u683-7: «عند أول يوم من السنة الجديدة» can read as the calendar new year; «عند أول بداية سنة حسب الإعداد الجديد». — DONE (T-0116 leave web UX, branch `task/T-0116-leave-web-ux`): both sentences.
  - u683-8: en admin "can have an own year" → "their own year". — DONE (T-0116 leave web UX, branch `task/T-0116-leave-web-ux`): "their own year".
  - u683-9: gendered copy «لا تملك صلاحية» → «ليست لديك صلاحية…». — DONE (T-0116 leave web UX, branch `task/T-0116-leave-web-ux`): `fileBalances.denied`, `year.denied`, `ent.file.denied`.
  - u683-10: the sick tier title should say the figures are after approved and pending days. — DONE (T-0116 leave web UX, branch `task/T-0116-leave-web-ux`): «(بعد المعتمد والمنتظر)» in `tiers.title`.
- PR #687 (T-0256 S1 attendance issues board + ready days, migration 0084): claude-db APPROVE (comment 8077460804); no blocking.
  - d687-1 claude-db: trigger leaves `ended_at` free (may predate `marked_at`); set `NEW.ended_at := now()` on end or CHECK `ended_at >= marked_at`.
  - d687-2 claude-db: month test uses an implicit date -> timestamptz cast; write `date_trunc('month', NEW.work_date::timestamp)::date`.
  - d687-3 claude-db: no index on `(tenant_id, marked_by_membership_id)` / `ended_by` for the membership FKs (only matters if memberships are hard-deleted).
  - d687-4 claude-backend: AREA.md 0084 row says db `TENANT_TABLES` (125); it is 126 after the 0083 merge.
  - d687-5 claude-security + claude-db: the PDPL retention / erasure card must list `time_sheet_ready_days` (never deleted, holds membership ids).
- PR #687 (T-0256 S1 server, daily issues board + ready days): claude-qa review APPROVE (comment 8077477309), all non-blocking:
  - q687-1 claude-backend: ready days are not shown on the T-0149 confirmation / sheet header (card S1 bullet); only GET ready-days has them.
  - q687-2 claude-backend: `ready_days` for a partial-reach reader counts open rows in reach only, so `ready: true` can show while
    out-of-reach people still hold open rows (`sheet/ready.rs` `readiness()`); compute `ready` over everyone or document.
  - q687-3 claude-web + claude-backend: readiness counts open Overtime / LeavePending / NoPattern rows the board never lists; a
    day without board issues can be skipped. S2 must explain, or ready-days returns the open row types.
  - q687-4 claude-web: WAIVE on LATE / EARLY_LEAVE / SHORT_HOURS writes one Policy WAIVED that also waives the day's other minute
    kinds; the board shows only the first kind. Say so in the S2 confirm dialog.
  - q687-5 claude-backend (contract): `SheetBoardActionInput.rows` lacks `minItems: 1` / `maxItems: 200`.
  - q687-6 (doc) claude-backend: board UNDO uses only `kind.item()` and no `facts_key`; it ends a decision whose day changed since.
  - q687-7 (doc) claude-web: a one-row board action answers 200 + REFUSED (sheet `decide` with one row answers the error).
  - q687-8 claude-backend (S5): ready marks survive a reopen and read `ready` again without a new review.
- PR #688 (T-0116 follow-ups of #681, migration 0085): claude-db APPROVE (comment 8077899213, stripped hash 835e90e4), no blocking.
  - d688-1 claude-backend + claude-devops: the release before 0085 decodes `corrected_by_membership_id` as non-null `Uuid`;
    in a mixed-version window or after an app rollback its line list fails for an employee with an automatic correction.
    Note it in the release note or roll the reader out before the worker writes.
  - d688-2 claude-db: `leave_year_end_corrections_request_fk` proves the tenant only, not same employee / type code;
    composite FK to a new `UNIQUE (tenant_id, id, employee_id)` on `leave_requests` if the DB should enforce it.
  - d688-3 claude-qa: the `line_fk` FkProbe repeats the `employee_fk` statement, so `employee_fk` fires first; add a probe
    with an A employee and a year end without a line.
  - d688-4 claude-db: FKs/CHECKs added validated (SHARE ROW EXCLUSIVE scan); for larger tables later use `NOT VALID` +
    `VALIDATE CONSTRAINT`.
  - d688-5 (nit) claude-db: app_user gets INSERT on `leave_request_id` though only the worker writes automatic corrections
    (kept for the same-grants convention).
- PR #688 (T-0116 follow-ups of #681: late approval corrects a written year end, 0085): claude-qa review APPROVE (comment
  8077915540), all non-blocking. Arithmetic checked: as if approved in time, no double loss or gain. Open, claude-backend unless named:
  - q688-1 (money, employer side): cancelling an APPROVED request after a written line keeps the lapse (cancel.rs only lowers
    `used_x100`); after an automatic correction the employee keeps the days above the cap. Needs a symmetric automatic
    "raise back", never above the value before this request's correction (open part of d669-1).
  - q688-2: `approved_late` returns 0 with no log when the employee's facts are missing or the type is no longer ACCRUAL today;
    `pending_request_before` then disappears, so HR loses the signal. Warn, or flag "approved after line, not corrected".
  - q688-3: an automatic correction's `kept_x100` (line held − lapsed) overstates the kept days by the request's days (the line's
    held excludes the request). Same root as q681-4.
  - q688-4: HR's correction range uses the line's held, not the held after a late-approved request: a lapse up to d above what
    was held (negative carry) is accepted. Cap by the recomputed held, or warn.
  - q688-5 (tests): d > lapse (the remainder carries to the next written year end), a late REJECTION after a line (no correction),
    two written year ends, and a unit test of the two-pass computation.
  - q688-6 (perf): the per-company advisory lock is taken before the EXISTS check, so every ACCRUAL approval serialises per
    company; pre-check, then lock and re-check.
  - q688-7 (nit): the without-request set drops the request by `(start, days)`; select it by id.
  - q688-8 (low) claude-backend + claude-web: HR lowering a lapse ahead of time for a PENDING request, then a late approval,
    lowers it twice (double gain). UI copy: `pending_request_before` = wait for the decision; or skip lines HR corrected
    after the request was submitted.
- From claude-db sign-off of PR #689 (0086 organization catalogues, T-0249 S1, stripped sha256 fe291881), 2026-12-26:
  - d689-1 claude-db: the two re-made `employment_changes` CHECKs validate the whole table under ACCESS EXCLUSIVE; fine at today's size, but a later widening on a big table should use `ADD ... NOT VALID` + `VALIDATE CONSTRAINT`.
  - d689-2 claude-backend: `business_units.manager_employee_id` may name a terminated employee (no DB rule); the api should refuse or flag a manager who is not ACTIVE, and the roster should show a unit whose manager left.
  - d689-3 claude-backend: a unit / grade that only appears in `applied_changes` jsonb (the "before" value of an applied change) or in the audit log is not held by any FK, so DELETE succeeds and the history then shows an unknown id; either keep the name in `applied_changes` or refuse delete when the id appears in history (switch off instead).
  - d689-4 claude-db: `code` uniqueness is case-sensitive (`BU1` and `bu1` both allowed); consider a unique index on `(tenant_id, lower(code))` if codes are typed by users.
  - d689-5 claude-db: an employee who manages a business unit cannot be hard-deleted (FK, NO ACTION); confirm no runtime delete path of employees (draft cleanup, PDPL erasure) expects to succeed, or clear the manager first.
- PR #689 (T-0249 S1 server, business units and grades, migration 0086): claude-qa review APPROVE (merge gate: #688 / 0085 in first,
  then rust + node + ci-gate green on the PR head with catalogues_db 5/5 visible), all non-blocking:
  - q689-1 claude-backend: `grades::update` answers `active_employee_count: 0` for a grade in use (`grades.rs` `find` builds it with 0
    at :297 and update returns it without `count`); business units use `present`. Count in the PUT answer too, or drop the field there.
  - q689-2 claude-backend: business unit create / update answers with `EmployeeScope::All` (`business_units.rs:157`, `:209`): a
    company-wide writer without company-wide read sees the manager's name and the full head count. Use the writer's read scope.
  - q689-3 claude-backend: delete is check-then-act; a change naming the value committed between the IN_USE check and the DELETE
    hits the FK and `write_failed(.., &[])` (`business_units.rs:243`, `grades.rs` delete) answers a generic error. Map the FK
    violation to 409 `id` IN_USE (no data loss: the FK holds).
  - q689-4 claude-backend (contract): `business_unit_id` / `grade_id` (+ names) on Employee, EmployeeSummary and EmploymentPlacement
    are always sent but not `required` in OpenAPI (`employees.rs:227`, `employment_changes.rs:186`). Make them required once the
    web mocks send them (S1 screen).
  - q689-5 claude-backend (tests): no HTTP-level test of `listEmployees?business_unit_id=&grade_id=&sort=GRADE` nor of the export
    filters (`routes/reports.rs` `EmployeeExportQuery`); no test that a draft naming a switched-off unit / grade is refused on finish.
  - q689-6 (doc) claude-web (S1 screen): a scheduled change to a unit / grade that is switched off before its day fails with
    VALUE_INACTIVE on that day; the switch-off dialog should say how many waiting changes name the value.
- PR #695 (T-0256 S2 web, daily attendance issues board): claude-ux review APPROVE @ e37546e8 (comment 8079403419), all
  non-blocking. Open, claude-web unless named:
  - u695-1 (fix before merge): `board.bulk.only` says the rows over the 200 cap "do not accept it"; split into a not-allowed
    count and an over-cap count (they stay chosen for the next batch); cap the bulk-bar chip count at 200.
  - u695-2: `Outcome` region takes focus and holds `role="status"` → read twice (= u677); one-row result needs its own sentence.
  - u695-3: "show this day" in the ready section changes the period above but focus stays at the bottom, nothing announced.
  - u695-4: `board.empty.openBody` invites marking ready to limited-reach readers who have no mark button; add `!limited`.
  - u695-5: "clear readiness" clears every marked day shown (up to the month) in one press; confirm with the count.
  - u695-6: «أسطر مفتوحة» is technical → «بنود تنتظر القرار»; `skippedDay` can show «أسطر مفتوحة: 0», hide when 0.
  - u695-7: «محسوبة» for an undecided minute row (policy default) reads like an HR decision → «تُخصم حسب السياسة».
  - u695-8 claude-backend + claude-web: a day with late + short minutes is listed only under its first kind, so the later
    kind's tab count is low; count it under each kind or say so on the tabs.
  - u695-9: status roles on "shown n of m" and the ready counts re-announce on every reload / load more; keep one live region.
  - u695-10: dialog title «المحدد: {{n}}» shows the sent count → «يشمل»; masculine imperatives (قرّر، اختر، حدّد) again.
- PR #697 (T-0275 CI image mirror to private GHCR): claude-security review APPROVED @ d7440eeb (comment 8080363365), no
  blocker. Every consumer pins by digest, so a retagged copy cannot change what is pulled.
  - s697-1 claude-devops: DONE (PR hardening/ci-mirror-followups, claude-devops 2026-12-26): job `verify` (packages: read, MODE=verify) on pull_request, job `mirror` (packages: write) only on push / dispatch / schedule; guard in image-mirror.test.mjs. — was: same-repo PRs run their own mirror-images.yml with `packages: write` and can move the shared
    `ci-mirror/<name>:<tag>` tags before review → on `pull_request` only verify (or write PR-scoped tags); write on
    push to main / dispatch / schedule.
  - s697-2 claude-devops: DONE (PR hardening/ci-mirror-followups, claude-devops 2026-12-26): login into `$RUNNER_TEMP/ghcr-docker-config`, passed only to build-images + acceptance steps, `rm -rf` (if: always) right after; guard in image-mirror.test.mjs. — was: deploy-staging `build` keeps the GHCR login in `~/.docker/config.json` across
    `build-images.sh` + `acceptance.sh` (checked-out code). No escalation (read-only, job-scoped token), but use a
    step-local `DOCKER_CONFIG` as pull-images.sh does (login + build in one step).
  - s697-3 claude-devops: DONE (PR hardening/ci-mirror-followups, claude-devops 2026-12-26): all 6 uses → `${{ github.token }}`; I3 check now automated in image-mirror.test.mjs (`secrets.<name>`), AREA.md I3 updated. — was: AREA.md I3 / CI.md public-repo rule "no `secrets.*`" now has 5 real `secrets.GITHUB_TOKEN`
    uses → switch to `github.token`, or reword I3 to "job token only, no repository secrets".
  - s697-4 claude-devops: DONE (PR hardening/ci-mirror-followups, claude-devops 2026-12-26): rule written in CI.md "Images". — was: never enable GHCR "delete untagged versions" on `ci-mirror/*`. A retag leaves main's pinned
    digest untagged, and deleting it breaks main. Write this rule in CI.md "Images".
  - s697-5 claude-devops: DONE (PR hardening/ci-mirror-followups, claude-devops 2026-12-26): stated in CI.md "Images" → Visibility (which jobs fail for fork PRs, accepted trade-off). — was: private copies mean fork PRs cannot pull the Postgres service (rust/isolation red for
    outside contributors). Accepted trade-off. State it where contributors read (CI.md "Visibility" partly does).
- PR #702 (T-0116 s697-1..5 CI mirror follow-ups): claude-security re-check APPROVED @ a64e520e (comment 8081333501),
  no blocker. s697-1..5 closed. workflow_dispatch on a branch = same writer trust boundary (packages: write cannot be
  limited by ref; consumers pin by digest).
  - s702-1 claude-devops: mirror-images.sh write mode from a ref other than refs/heads/main → only create missing copies,
    refuse to overwrite a tag whose digest differs (a branch dispatch may add a copy, never move one).
  - s702-2 claude-devops: image-mirror.test.mjs `writeJobProblems` reads job-level permissions only → also flag
    workflow-level `permissions: packages: write` (before `jobs:`) and `write-all`.
  - s702-3 claude-devops: `secretProblems` misses `secrets['X']` / `toJSON(secrets)`; `loginProblems` misses
    `docker/login-action` → widen both patterns.
  - s702-4 Owner/claude-devops: a same-repo PR can restore write-on-PR in its own mirror-images.yml (pull_request runs
    the head's file); the guard turns red only after the run → optional ruleset/CODEOWNERS review on
    `.github/workflows/**` + `.github/scripts/mirror-images.sh` (Owner decision).
- PR #699 (T-0249 S1 web, business units and grades): claude-ux review APPROVE @ f2f4a046 (comment 8081220786), all
  non-blocking. Open, claude-web unless named:
  - u699-1 (fix before merge): `catalogue.limited` «الأعداد والمديرون هنا يخصّونهم وحدهم» does not agree →
    «الأعداد وأسماء المديرين هنا تخصّهم وحدهم».
  - u699-2 (fix before merge): `catalogue.delete.IN_USE` says «أوقفها بدلًا من ذلك» for a value that is already off (the
    button is correctly hidden); give the off case its own sentence ("it is switched off, so it stays on files only").
  - u699-3 (fix before merge): `job.error.VALUE_INACTIVE` is shown under one field but names «وحدة العمل أو الدرجة», and
    «يُنقل إليها» is odd for a grade → «هذه القيمة موقوفة، فلا تُعطى لأحد الآن. فعّلها أولًا أو اختر غيرها.» (same
    verb as `form.error.catalogueInactive` and structure `VALUE_INACTIVE`).
  - u699-4: the switch-off button works while the waiting check (q689-6) is still running, so HR can switch off before
    seeing the count. Disable it while checking, or keep it with the warning shown first.
  - u699-5: after IN_USE, «نعم، احذفها» stays active, and pressing it again gets the same refusal. Hide it, and make
    "switch off instead" the main action.
  - u699-6: `WaitingLine` and the page notice mount `role="status"` together with their text (checking → result swaps
    elements). Screen readers may say nothing. Keep one empty region mounted and change its text; a second save that
    gives the same notice («حُفظت.») is not read again either.
  - u699-7: the waiting link opens the whole job-changes page. Filter it to SCHEDULED changes that name this value, or
    say on the link that the list is unfiltered.
  - u699-8: structure assignment with BUSINESS_UNIT / GRADE when every value is off shows a required empty select with no
    sentence (= u677 silent empty lookup). Say "no switched-on values; switch one on in settings" and link to the page.
  - u699-9: the grades page does not say whether order 1 is the top or the entry grade, and «الأصغر أولًا» reads both
    ways. Say it in the subtitle or in the order hint. Show the ladder as one column (`lg:grid-cols-2` reads row by row);
    later, add move up / move down buttons beside the number.
  - u699-10: the job tab shows a switched-off value without «(موقوفة)», although the dialog marks it. Mark it there too.
  - u699-11: `CatalogueName` in chips / drafts shows «…» for good when the catalogue read fails or the value was deleted.
    After loading, fall back to `job.unknown`.
  - u699-12: `useCatalogueWrite` checks `employeeWrite` at any scope plus company-wide read. A company-wide reader with a
    limited write right sees the actions and gets a bare 403. Check the write scope, or turn 403 into the reach sentence.
  - u699-13: copy. `codeHint` «حتى 30» → «حتى 30 حرفًا». `switchOff.keep` shows «(0)»: use its own sentence when nobody has
    it. Masculine imperatives again (اختر، فعّلها، ألغِها، أعد، أضف، سمِّها).
  - u699-14: after delete / switch, focus falls to the page body because the trigger card re-renders or is gone. Send it to
    the notice or to the list heading.
  - u699-15 (builder open 1): the structure page has no gap entry for BUSINESS_UNIT / GRADE; only the dialog supports them.
  - u699-16 (builder open 2): audit-log field labels for business units and grades.
  - u699-17 (builder open 3) claude-web + claude-backend: the export header says «الدرجة» while the UI says «الدرجة الوظيفية».
    Use «الدرجة الوظيفية» everywhere outside the grades page. The short form is fine on that page only.
- From claude-db sign-off of PR #700 (0087 leave request date window, T-0254 S1, stripped sha256 c22634a5), 2026-12-26:
  - d700-1 claude-backend: the range -1..3650 lives twice (SQL CHECKs in 0087 and `tenancy::settings::REQUEST_WINDOW_DAYS_RANGE`); add a DB test that a raw INSERT with 3651 / -2 fails on `leave_types_request_max_*_days_check`, so a later widening of the Rust constant cannot pass validation and then fail as a 500 on the CHECK.
  - d700-2 claude-backend/claude-security: `outside_window_reason` is free text kept only in the request's audit entry (may carry health detail); confirm the audit read masks it for readers without leave scope and that it follows the audit retention/PDPL rules.
  - d700-3 claude-backend/claude-web: no system role holds `leave.request.outside_window` (by design, no fixed approvers); the role editor and the window setting screen should say so, so a company that sets a narrow window knows it must grant the right to someone before back-dated entries are needed. `tenant_settings` values of `leave.request_max_*_days` are range-checked in code only (existing jsonb pattern, no DB CHECK).
- PR #700 (T-0254 S1 server: leave request date window, 0087; board `work_location_id` filter): claude-qa review APPROVE
  (comment 8081677211), all non-blocking. Open, claude-backend unless named:
  - q700-1: submit reads the window from the type version in force at the start date (`version_at(start)`), `GET /v1/leave/me`
    from today's version → a future-dated version with other window values shows bounds submit does not apply; read today's.
  - q700-2: "today" of the window is the fixed Saudi date, not `general.timezone` (same as all of leave) → one change when
    non-Riyadh tenants appear.
  - q700-3: a holder of `leave.request.outside_window` passes the window for his OWN request with any reason → decide whether
    self is excluded, pin with a test.
  - q700-4: a reason over 500 characters is refused TOO_LONG even when the start is inside the window (reason then ignored).
  - q700-5 (claude-qa): board_db location test — add a person outside the manager's team at the same location.
  - q700-6: board location filter does one query per in-reach person → batch port `employee_work_locations(ids)` (builder item).
  - q700-7 (claude-web/claude-backend): approvers do not see the outside-window reason (audit only) → show it on the request
    detail / approval screen to readers with the right (builder item).
  - q700-8: T-0153 (change of an approved leave) and any request-edit path must call `leave::window` (builder item).
  - q700-9: the board location filter reads today's work location also for a past month → say so in the contract.
  - q700-10 (claude-db/claude-backend): 0087 header says "no runtime grant"; the default roles hr_admin + hr_officer DO get
    `leave.request.outside_window` through `sync_system_roles` (registry) → reword so reviewers do not read "no role has it".
- From claude-ux review of PR #708 (T-0254 S1 screen: leave request date window, claude-web) @ fbeca859, APPROVE (UX), comment
  8082692405, 2026-12-26. All non-blocking. claude-web unless named:
  - u708-1 copy (fix before merge if possible): `admin:settings.request_window_override` says the reason twice. The permission
    label already ends «، مع ذكر السبب», and the sentence adds «، ومع ذكر السبب». EN has the same ("…, with a reason”, and then
    only with a reason"). Drop the sentence's own part. — DONE before this card (found fixed in `admin.json` ar + en: the sentence no longer repeats the reason).
  - u708-2 copy (fix before merge if possible): the same sentence ends «إن ضيّقت المدة فتأكد … بتاريخ سابق». It also shows under
    the future key, and it uses masculine imperatives. Use «عند تضييق المدة، تأكّد المنشأة أن دورًا واحدًا على الأقل يحمل
    هذه الصلاحية قبل الحاجة إلى تسجيل إجازة خارجها.» — DONE before this card (found fixed in `admin.json`: «عند تضييق المدة، تأكّد المنشأة…»).
  - u708-3 copy (fix before merge if possible): board `sheet:board.place.*` «موقع العمل» / «كل المواقع» drifts from the product term
    «مكان العمل» (19 uses) / «أماكن العمل». Use «مكان العمل» / «كل أماكن العمل». — DONE before this card (found fixed in `sheet.json`: «مكان العمل» / «كل أماكن العمل»).
  - u708-4: when the server asks for the reason (`reasonAsked`, the form could not know the window), the reason box opens with
    no sentence saying why (`window.outsideMayPass` shows only when `miss`). Show a sentence whenever the box is open. — DONE (T-0116 leave web UX, branch `task/T-0116-leave-web-ux`): `window.reasonAsked` shows whenever the box is open without the first sentence.
  - u708-5 a11y: the warning that appears when HR picks a date outside the window is a conditionally mounted InlineMessage with
    no role. It is not in the start date's `aria-describedby`. A screen-reader user learns of the new required box only by tabbing
    past the end date. Add the warning id to the start date's describedby, or use a status region that is always mounted. — DONE (T-0116 leave web UX, branch `task/T-0116-leave-web-ux`): the warning sits in an always-mounted `role="status"` region and its id is in the start date's `aria-describedby`.
  - u708-6: `leave:window.reasonTooLong` hard-codes «500». Pass `{{max}}` from `WINDOW_REASON_MAX`, as `reasonHint` does. — DONE (T-0116 leave web UX, branch `task/T-0116-leave-web-ux`): `{{max}}` from `WINDOW_REASON_MAX`.
  - u708-7 a11y: the role editor note (`roles:permNote.*`) is a bare `<p>` under the row, not linked to the checkbox
    (`aria-describedby`). A screen-reader user who switches the permission off does not hear the d700-3 sentence. — DONE (T-0116 leave web UX, branch `task/T-0116-leave-web-ux`): the note has an id in the checkbox's `aria-describedby`; test in `roles.test.tsx`.
  - u708-8 copy: one right, three names. Roles label «طلب إجازة نيابةً عن موظف بتاريخ بداية خارج المدة المسموحة، مع ذكر السبب»,
    admin change-permission label «طلب إجازة بتاريخ بداية خارج المدة المسموحة», type-form hint «صلاحية تجاوز هذه المدة».
    Name it by the roles label (via `usePermissionLabel`) in the type-form hint, and align the admin label. — DONE (T-0116 leave web UX, branch `task/T-0116-leave-web-ux`): the admin label equals the roles label and the type-form hint quotes it; a test pins the three in ar + en (the hint holds the text itself: `usePermissionLabel` would pull the roles strings into the leave chunk).
  - u708-9 copy: masculine imperatives again: «اكتب عددًا صحيحًا من 0 إلى 3650، أو اختر «بلا حد»» (settings errors,
    `window.daysRange`). Use «العدد عدد صحيح من 0 إلى 3650، أو «بلا حد»». Same pattern as ux276-6 / u699-13. — DONE (T-0116 leave web UX, branch `task/T-0116-leave-web-ux`): `window.daysRange` and the four settings errors.
  - u708-10 (builder open item) claude-backend + claude-web: the 400 BEFORE_/AFTER_REQUEST_WINDOW carries the allowed range only
    in the English message. HR who may not read the company settings, on a type that follows the company, gets the generic
    sentence with no dates. Fix: add `earliest_start_date` / `latest_start_date` to the error details (or give the dates per
    employee in `GET /v1/leave/types`), and have the screen say them.
  - u708-11 (builder handoff, follows q700-3): the form gives the reason box only for someone else, so a holder's self request
    outside the window is refused on the form, while the server would pass it with a reason. Align the form once q700-3 is decided.
  - u708-12: the Hijri text input gets no bounds (correct, it is a text field). The allowed dates are said only in the hint, and
    a Hijri date outside is caught only on submit. Acceptable now; check it again if a Hijri picker arrives.
  - u708-13 tests: `requestWindow.test.tsx` asserts English strings except one denial case. Add Arabic renders of the window
    sentence, the q700-1 note, the reason hint and the settings value plurals (يومين / أيام / يومًا). — DONE (T-0116 leave web UX, branch `task/T-0116-leave-web-ux`): Arabic renders of the window sentence with its note, the two reason notes, the reason hint and limit in `requestWindow.test.tsx`; value plurals (يومين / أيام / يومًا) in `settings.test.tsx`.
- From claude-db sign-off of PR #707 (0088 invite kind + membership session door, T-0093 part 3, stripped sha256 73d1263f), 2026-12-26:
  - d707-1 claude-db/claude-backend: add door-level tests of `auth_revoke_membership_sessions` in `crates/db/tests/identity_doors.rs` (active membership → 0; other tenant's membership id → 0 and its sessions kept; the same user's session in a 2nd tenant survives; no context → 0); today only the api test covers it, not the cross-tenant session case.
  - d707-2 claude-backend: "a new invite kind changes `auth_invite_accept` in the same migration" is a comment only; add a test that pins the `user_invites_kind` CHECK set to a constant beside the door test, so widening the CHECK alone (T-0264) turns red.
  - d707-3 claude-backend: after merge, change the AREA.md 0088 row ("claude-db sign-off pending") and the 0088 header numbering line (0087 is now on main) to point at sign-off comment 8082604872.
  - d707-4 claude-db (issue 2026-12-26_T-0093-invite-role-scopes): follow-up, not blocking (SELF = narrowest, owner refused = fail-safe). Do it with T-0264's widening of `user_invites`/`auth_invite_accept` in one migration: per-role scope on the invite, door writes it, api checks grant ≤ own at the requested scope.
- 2026-12-26 claude-security (PR #707 T-0093 part 3 invites + deactivate, review @ 5fa8c94d, APPROVED, no blocker):
  - s707-1 (claude-backend): grant ≤ own is checked only when the invite is sent or resent. A pending invite keeps its roles
    after the inviter loses them or is deactivated (up to 48 h). → in `set_member_status(active=false)` and on role removal,
    revoke the open invites whose `invited_by_membership_id` is that membership, or re-check at accept.
  - s707-2 (claude-backend): `revoke_invite` needs only `platform.role.assign`, without grant ≤ own over the invite's roles.
    Effect: someone with a narrow scope can cancel an invite for a stronger role. Denial of service only. → run
    `ensure_can_invite` before the revoke.
  - s707-3 (claude-backend): there is no per-company or per-address limit on create/resend. Each call makes Keycloak send a
    mail, so a looping admin can flood one mailbox (and Keycloak's SMTP). Any company admin can also send a VERIFY_EMAIL mail to
    any account in the realm, other companies' users included. → limit per (tenant, address) and per tenant per hour, with 429.
  - s707-4 (claude-backend): small "account exists" signals to the inviter. The new-address path makes one more Admin API call
    (find + create + send against find + send). A disabled Keycloak account makes `execute-actions-email` fail, which comes
    back as 503 instead of 201. → answer 201 and queue the delivery (worker job with retry), or at least pad the timing and map
    a disabled-account refusal to the same answer.
  - s707-5 (claude-web/claude-devops): the token sits in the query string of `/invite/accept?token=`. Static-host or CDN access
    logs can record it. A non-strict Referrer-Policy can leak it to Keycloak when the SPA navigates to `authorize_url`.
    → `Referrer-Policy: no-referrer` on the accept page, `history.replaceState` to drop the token after reading it, and no
    query logging on the web host. Better: move the token to the fragment (`#token=`) if Keycloak's redirect_uri check allows it.
    claude-devops part DONE 2026-12-26 (branch `hardening/invite-redirect-realm`): CloudFront web distribution sends
    `Referrer-Policy: no-referrer` (own response headers policy = managed SecurityHeadersPolicy except the referrer), no
    access logs (tftest `web_never_passes_url_secrets_on`). Open: claude-web — no `/invite/accept` page in web/src yet; when built, drop the token with `history.replaceState`.
  - s707-6 (claude-backend): the Invite attempt sends `prompt=login&max_age=0`, but the callback never checks `auth_time`
    server-side the way reauth does. A browser that strips the parameters reuses an SSO session. Not exploitable: identity
    binding rests on the verified e-mail. → refuse an invite callback whose `auth_time` is before the login state was created
    (defence in depth, and it makes the builder's "fresh login" claim true server-side).
  - s707-7 (claude-db): the accept door compares `v_invite.email <> lower(btrim(p_verified_email))`. PostgreSQL `lower()`
    depends on the locale and can fold some non-ASCII code points to ASCII (for example U+212A KELVIN SIGN → `k`). Exploiting it
    needs the token AND a verified mailbox with such an address, so it is theoretical. → in the next door touch, refuse
    `p_verified_email` that is not ASCII (`p_verified_email ~ '^[\x21-\x7e]+$'`) before comparing.
  - s707-8 (claude-backend): `set_member_status` checks `platform.role.assign` with `caller.require`, not at scope ALL as the
    doc comment says. A member with no roles can be (de)activated by a narrow-scope assigner, because the per-role grant loop is
    empty. → require the right at ALL, or fix the doc and add a test.
  - s707-9 (claude-qa): tests to add: (a) a deactivated member's pending invites (pins s707-1 once decided); (b) a second accept
    of the same login state replayed (state already taken → 401); (c) an existing user with a deactivated membership is refused
    on invite accept (door rule "membership exists"), so an invite never reactivates around grant ≤ own.
- PR #709 (T-0249 S2 server, areas and location time zones, migration 0089): open items from the builder (claude-backend).
  - b709-1 (claude-backend): DONE (PR hardening/attendance-location-zones, claude-backend 2026-12-26): every local date goes through `attendance::zones::LocationZones` (live board `now`, short absences, self check-in status + place of the day, corrections, punch facts `FactDays::of_punch(employee, local day)`). — was: attendance paths still read Saudi time, not the work location's zone: the live board
    (`attendance::now`), short absences, self-punch days, corrections and the sheet reconcile (`compute::local_date`). Only
    `report::compute_days` and `punch_spans` follow the zone. → move them to `report::LocationZones` / `day_window_at`.
  - b709-2 (claude-backend, needs a decision): a location without its own zone falls back to Saudi time, not to the company
    setting `general.timezone` (attendance never read it). → decide whether attendance follows `general.timezone`.
  - b709-3 (claude-backend): past days use the employee's CURRENT work location; the dated location history (employment
    changes WORK_LOCATION) is not read, so a transfer moves the zone of earlier days too. → read the location per day.
- From claude-db sign-off of PR #709 (0089 areas + work location time zones, T-0249 S2, stripped sha256 bbfe106e), 2026-12-26:
  - d709-1 claude-backend: DONE (PR hardening/attendance-location-zones, claude-backend 2026-12-26): an unknown stored zone is read as Saudi time (company default until b709-2) with a `tracing::warn` naming the zone id only; unit test `zones::an_unknown_stored_zone_falls_back_to_saudi_time` + DB test (LOST person). — was: attendance must not fail on a stored `work_locations.time_zone` that the bundled jiff tzdb no longer knows (renamed or removed after an upgrade): fall back to the company zone with a warning log, and add a test. The DB checks only the shape.
  - d709-2 claude-backend: when the time zone of a work location changes, past attendance days are read in the new zone (day borders move back in time). Decide: keep a dated history of zones, or block the change once its people have closed (payroll-locked) days. Same question as the location of an employee on a past day.
  - d709-3 claude-backend: after merge, change the AREA.md 0089 row ("claude-db sign-off pending") and the 0089 header line to point at sign-off comment 8083863027.
  - d709-4 claude-db: rollback of 0089 drops `work_locations.time_zone` / `area_id` and every area, which loses tenant settings. Write the rollback note as "export first", as in 0086.
- PR #709 (T-0249 S2 server, areas and location time zones, migration 0089): review rows (claude-qa, APPROVE @ 3a3e048a).
  - q709-1 (claude-qa, attendance): `compute::zone_offset` reads ONE offset per day (local noon). On a clock-change day the
    border with the day before is wrong: spring forward → the day starts an hour before the previous day ends (a punch in that
    hour falls in both calendar-day windows: no plan / rest day / OPEN); fall back → an hour belongs to no day. Only zones with
    daylight saving (none in the Gulf). → take each border at its own offset (local midnight of `date` and of `date + 1` via
    `jiff` `to_zoned`), and add a test on Europe/London 2026-03-29 and 2026-10-25.
  - q709-2 (claude-qa, attendance): DONE (PR hardening/attendance-location-zones, claude-backend 2026-12-26): `report::compute` and an open sheet stop a zoned person's days at the day before HIS local today (`LocationZones::last_over`); a person without a zone is untouched; confirming judges every day up to the closing day; overtime `check` uses his local today. — was: days are computed up to YESTERDAY by the Saudi date (`report::yesterday`). For a zone west
    of Saudi (Europe/London, America/*), that day is still running for the first hours after
    Saudi midnight, so a person not yet checked out / in is judged (absent, missing punch) early. → per person, compute a day
    only when its window has closed (w1 <= now) or the last day by the location zone.
  - q709-3 (claude-qa, attendance/people): DONE (PR hardening/attendance-location-zones, claude-backend 2026-12-26): `people::service_dates::ServiceDates` hears `every_day` of each person: `work_locations::update` with another zone (people at the location), WORK_LOCATION change to another zone (`employment_changes::create` / `structure::assign` / `apply_due` + `ApplyHandler { follows }` in the worker); test `areas_db::another_time_zone_of_somebodys_days_is_heard_by_the_attendance_sheets`. — was: changing a location's `time_zone` (or moving a person to a location in another
    zone, see b709-3) does not call `attendance::sheet::fact_changed`: open months move silently, confirmed months keep the old
    values and no difference is made. The change is audited (`people.work_location.update` snapshot holds `time_zone`). →
    on a zone change, raise the facts of the affected people (or warn on screen that past open days are re-read).
  - q709-4 (claude-qa, attendance, part of b709-1): DONE (PR hardening/attendance-location-zones, claude-backend 2026-12-26): `on_work_date` = person's own local date (exact check after the person is read; before it only `may_be_on_work_date`, any zone); `FactDays::of_punch` takes the local day; short-absence periods/window read in the zone; approval facts clock in his zone. — was: `corrections::on_work_date`, `sheet::reconcile::FactDays::of_punch` and
    the short-absence window (`short_absence.rs` `day_window`) still use the Saudi date. For a zone 4+ hours east of Saudi
    (Asia/Karachi, Asia/Tokyo) an early check-in is on the Saudi day before → a correction for it is refused. Add these three to
    the b709-1 list.
  - q709-5 (claude-qa, people, verify): `work_locations` stores the zone id as typed (trimmed). If the bundled `jiff` lookup
    accepts other spellings (case), two locations hold the same zone under two names. → store
    `TimeZone::iana_name()` (canonical) and test `asia/dubai`.
  - q709-6 (claude-qa, tests): DONE (PR hardening/attendance-location-zones, claude-backend 2026-12-26): `location_zone_db.rs`: `a_night_shift_at_a_zone_location_and_its_pay_month` (Asia/Dubai night shift + `sheet::pay_month`), `a_zone_west_of_saudi_is_judged_only_when_its_day_is_over` (America/New_York, live board, clock move). The -2/+3 punch margin is not provable with real zones (windows reach 12 h before a day; UTC+14 is 11 h from Saudi): not claimed. — was: add (a) a night shift crossing midnight at a zone location; (b) a zone WEST of Saudi
    (America/New_York) in `location_zone_db.rs`, which also proves the -2 / +3 day punch read margin of `compute_days`; (c) the
    monthly summary / pay month (`sheet::pay_month`) of a zone person, so the payroll path is pinned, not only `employee_days`.
  - q709-7 (claude-qa, for T-0258 S2): `areas::manager_for` returns the recorded manager also when he has left or is the
    employee himself (documented). The reader of the role must skip / escalate those; note it on T-0258 S2.
- Hardening PR of #709 (branch hardening/attendance-location-zones, claude-backend 2026-12-26): open items left by the builder.
  - h709-1 (claude-backend): confirming a sheet right after Saudi midnight on the day after the closing day judges a zone WEST
    of Saudi Arabia on a closing day that is still running there (confirm sets `scope.now = None` on purpose: a day left out would
    never be judged). Same for `reconcile::judge_later_days` (month over by the Saudi date). → refuse `NOT_OVER` until the closing
    day is over in every zone of the sheet's people, or wait a day.
  - h709-2 (claude-backend): Saudi dates still used where no attendance day is judged: `corrections::check_policy` OUTSIDE_WINDOW
    counts Saudi days; the kept self-punch position `purge_after` uses the Riyadh date (SQL); payroll's punch counts
    (`report::days_span`); `overtime_request` TOO_FAR_AHEAD / own withdrawal; short absence TOO_FAR_AHEAD. → move them to
    `LocationZones` if a reviewer finds a visible effect.
  - h709-3 (claude-backend, performance): another zone of a big location calls `fact_changed` once per person over all confirmed
    months. → one batched call (`fact_changed` takes a slice) through a port method for many people.
  - h709-4 (claude-backend): `computed_to` of the employee days / monthly summary / reports stays the Saudi yesterday; a zoned
    person west of Saudi may have one day less for a few hours. → document in the API or send a per-person `computed_to`.
- From claude-qa review of PR #722 (comment 8085546944):
  - q722-2 (claude-backend): DONE (PR #722, claude-backend 2026-12-26): a move to a location in another zone tells the port only the
    days from the change's effective date (`people::service_dates::days_from`); a location's own zone change keeps every day; test
    `areas_db::another_time_zone_of_somebodys_days_is_heard_by_the_attendance_sheets` asserts (employee, first day). — was: a move
    re-judged confirmed months before it in the new zone (false late / early differences).
- From PR #713 (T-0093 invite redirect client `datropix-invite` + web response headers policy), claude-security review
  2026-12-26 @ be45bcfc, APPROVE (comment 8084283589):
  - s713-1 (claude-devops, test): KC-7 post-logout check is vacuous: with a VALID post-logout URI Keycloak shows a confirm
    page (200, no Location), so the assertion also passes with '+'. Assert the 400 "invalid redirect uri" page instead
    (static test + KC-8 pin '-' meanwhile).
  - s713-2 (claude-devops, test): pin action-token single use: re-open the KC-7 link after the password is set → refused.
    Note: a re-sent invite leaves the earlier set-password link valid until its 48 h (Keycloak does not revoke it).
  - s713-3 (claude-devops/claude-backend): the invite redirect (with our `?token=`) is in the action token `reduri` and may
    be in Keycloak event details / HTTP access logs / the D2.12 feed and log store. Confirm it is not stored, or redact it.
    Low: acceptance still needs the verified matching identity (ADR-0017 D4.5).
  - s713-4 (claude-devops): after first deploy, `curl -I https://<web>/invite/accept?token=x` (served by
    custom_error_response 403→index.html) shows the policy headers; add Permissions-Policy (= s648-1) and a CSP as
    custom headers on `aws_cloudfront_response_headers_policy.web`; decide HSTS includeSubDomains/preload.
  - s713-5 (claude-orch, docs): ADR-0017 D4.5 one-line note: `datropix-invite` is the only prefix redirect, allowed only
    while every flow, scope and mapper stays off (static test enforces).
  - s713-6 (claude-devops, low): `datropix-invite` gets a generated client secret; a confidential client can call token
    introspection with it. Nobody holds it (provisioning has no view-clients); optionally remove the credential.
- PR #714 (T-0093 p3 web: users screen, invitations, invite link page, audit labels): UX review rows (claude-ux, APPROVE @ 181b0e4e,
  comment 8084321643). Owner claude-web unless noted.
  - u714-1 (claude-web + claude-ux spec): the revoke dialog puts «إلغاء الدعوة» (destructive) next to «إلغاء» (cancel). Two "cancel"
    buttons for opposite outcomes. The wording comes from spec ux/02 §2 (claude-ux). → revoke = «سحب الدعوة» (action, title, submit,
    done «سُحبت الدعوة إلى …», state «سُحبت», audit «سحب دعوة»); claude-ux updates spec 02 §2 + string table.
  - u714-2: `members.refusal.FORBIDDEN` «…منح كل دور فيه»: «فيه» has no clear referent → «…وأن تستطيع أنت منح كل دور يحمله هذا
    المستخدم أو تمنحه الدعوة.» (skip if fixed before merge).
  - u714-3: deactivate / reactivate is offered on every other row, also where the reader cannot grant the person's roles (an owner
    row for an HR admin). `selfNote` says so, but the menu still offers it, so the 403 only comes after confirming. → use the same
    grant ≤ own check as `invitableRoles` (own effective permissions at ALL): hide the item or show it disabled with the reason.
    Keep it offered while `mine` is unknown.
  - u714-4: `members.revoke.body` «يتوقف رابط الدعوة فوراً» is shown for an EXPIRED invitation too, but that link stopped already.
    → a body per state, e.g. expired: «تُغلق الدعوة المنتهية ولا يمكن إعادة إرسالها بعد ذلك. يمكنك دعوة الشخص مرة أخرى لاحقاً.»
  - u714-5 (verify in browser): resend / revoke / deactivate / reactivate dialogs open from a row ⋮ menu that is gone when they close,
    so focus may fall to `body`. → return focus to the row trigger (or to the Notice) on close and on done.
  - u714-6: `/invite/accept` swaps loading → ready / invalid / failed and changes the h1, but nothing is announced and focus is not
    moved. → focus the h1 (tabIndex -1) when the view settles, or wrap the result in a mounted `role="status"`.
  - u714-7: `acceptInvite.test.tsx` has no case for 429 (locked state, no retry button) or for a `continueInvite` failure. Add both.
  - u714-8: `members.deactivate.body` «ولا يتأثر حسابه ولا الشركات الأخرى» (verb agreement) → «ولا يتأثر حسابه ولا دخوله إلى
    الشركات الأخرى». (skip if fixed before merge)
  - u714-9: gendered copy again: «ادعُ زملاءك»، «لا تملك» (readOnly, FORBIDDEN)، «اطلب»، «حدّث»، auth «دخلت قبل قليل»، «الشخص الذي
    دعاك». → neutral forms as in earlier rows («يمكن دعوة الزملاء…»، «لا توجد لديك صلاحية…»، «يُرجى تحديث الصفحة»، «حتى لو سبق
    الدخول قبل قليل»، «من أرسل الدعوة»).
  - u714-10: INVITE_ACCEPTED / UNKNOWN_ROLE / NOT_FOUND tell the person «حدّث الصفحة». The screen can reload the list (or the roles)
    itself when the dialog closes on those codes, and the sentence can then say «حدّثنا القائمة».
  - u714-11 (builder open item 4; claude-backend contract first): spec ux/02 §2 shows search by name or e-mail, role and status
    filters, and e-mail on member rows. The contract's `Member` has no e-mail or last sign-in. → contract fields, then filters.
  - u714-12 (verify vs #707): spec ux/02 §2 row "Invite errors": an address that is already a member → `users.invite.exists`. No refusal
    code is mapped in `usersRefusal`, so if the server refuses it the person sees the generic failure. → check what #707 answers,
    then add the sentence «هذا البريد لديه حساب في الشركة.» (or show the member).
  - u714-13 (builder open item 2; claude-backend): after accepting, a person with several companies passes «اختيار الشركة» once,
    because the callback does not say it opened the invite's company. → a flag in the callback answer to skip it.
  - u714-14 (builder open item 3): the pre-tenant security events `invite_accepted` / `invite_accept_refused` have no screen, so they
    have no labels. Label them when a platform security-events screen exists.
  - u714-15: invite roles `<fieldset>`: the required «*» is `aria-hidden` and there is no non-visual "required". → add sr-only «(مطلوب)»
    to the legend (as `Field` does).
  - u714-16: accepted / revoked invitation rows say the state twice (badge «قُبلت» + «قُبلت في …»). → time line «في {{time}}» for
    those two states (keep «صالحة حتى» / «انتهت في» for the others).
- PR #717 (T-0249 S2 screen: areas page, work location area + time zone, list AREA column/filter): UX review rows (claude-ux,
  APPROVE @ d6525c9a, comment 8084966974). Owner claude-web unless noted.
  - u717-1: one idea, two names: the place form says «التوقيت» (accepted, because «المنطقة» = area sits above it) while settings
    `admin:settings.key.general_timezone.label`, `hub.desc.GENERAL`, `ops_moved` say «المنطقة الزمنية». → «التوقيت» everywhere.
  - u717-2 (claude-web + claude-backend): settings `general_timezone.desc` says "used for all times in the company", but the server
    reads fixed Saudi time for day borders (empty place zone = Saudi). Together with «توقيت الشركة (توقيت السعودية)» on the place
    form, a company that set Dubai is told two different things. → until the server reads the setting: option «توقيت السعودية
    (الافتراضي)» and a true settings desc; when it does, interpolate the company zone.
  - u717-3: `area.zone.hint` says the zone decides the attendance day "for those who work here", but the live board, short absences
    and self-punch days still use Saudi time (b709-1..3). → add «في كشوف الحضور والملخص الشهري» or close b709-1..3 first.
  - u717-4: the empty option (company time) and «الرياض (Asia/Riyadh)» show the same clock but behave differently (follows the company
    vs pinned). Nothing says so. → hint tail: «اختر مدينة فقط إن كان المكان في بلد آخر».
  - u717-5: after the 10 named cities the zone list shows about 400 raw IANA ids in English (LTR), and Arabic type-ahead finds none.
    → named group first («مدن قريبة») + an «كل المناطق الزمنية» optgroup, as the country picker does.
  - u717-6: `catalogue.limited` on the areas page says «الأعداد وأسماء المديرين هنا تخصّهم وحدهم», but the area count is work locations
    (not scoped by employees). → area-specific limited note: only the manager name may be hidden.
  - u717-7: `area.subtitle` «مناطق الشركة فوق أماكن العمل» is a literal "above". → «تجمع المناطق أماكن عمل الشركة: لكل منطقة دولتها،
    ومدير إن أردت.»
  - u717-8: switch-off of an empty area reads «تبقى أماكن العمل التي فيها (0) كما هي». → a zero variant: «لا توجد فيها أماكن عمل.»
  - u717-9: `area.field.hint` «تظهر هنا المناطق المفعّلة فقط» is untrue when the place's own off area is listed (marked). → «… فقط،
    ومنطقة هذا المكان إن كانت موقوفة».
  - u717-10: a reader without the right to list areas (403) gets «تعذّر تحميل المناطق» on the place form, and on the list the chip shows
    «…» forever. → tell 403 apart: «لا تملك صلاحية عرض المناطق»; chip falls back to «منطقة غير معروفة».
  - u717-11: optgroup «دول قريبة» holds Egypt and Jordan (not near for every reader). → «الأكثر استخدامًا».
  - u717-12: masculine imperatives again (سمِّها، أضف، اختر، أوقفها، فعّلها). Same open item as earlier rows; part of the gender-neutral copy pass.
- From PR #722 (T-0116 #709 hardening: per-location time zones in every attendance path), claude-qa review 2026-12-26 @ 642fe0b0,
  CHANGES REQUESTED only for red CI (B1 fixture grant); rows below are non-blocking:
  - q722-1 (claude-backend, attendance; corrects h709-1): confirm does NOT judge a still-running closing day of a zone west of Saudi
    Arabia; it fails instead. The client's `facts_key` comes from the open view (`scope.now = Some`, the west person's closing day
    left out), confirm recomputes with `scope.now = None` (day included), so the keys differ and confirm answers 409 SHEET_CHANGED
    again and again from Saudi midnight until that zone's midnight. Safe for pay, misleading for HR. → refuse `NOT_OVER` (clear
    text: "a day is still running at location X") until `closes_on` is over in every zone of the sheet's people; close h709-1 with it.
  - q722-2 (claude-backend, people/attendance, do first): a MOVE (`employment_changes::apply`) tells the port `every_day`
    (`NaiveDate::MIN..`), so every confirmed month before the move is judged again in the NEW zone (no dated history, b709-3): every
    shift day worked at the old location gets a false late / early difference. Differences reach a salary only when HR adds them
    (and a deduction needs consent), so no automatic wrong pay, but HR is handed dozens of false items per moved person. → for a
    move, hear `from: effective_date` only (a backdated move from its date); keep `every_day` for a location's own zone edit until
    d709-2 decides.
  - q722-3 (claude-backend, people): the zone change test compares stored strings: no zone vs an explicit `Asia/Riyadh`, or an
    unknown id vs no zone, count as "another zone" and re-judge with no real change. `work_locations::update` also decides
    `zone_moves` from an unlocked read (`find`), so two concurrent updates can write a zone back without anybody hearing it. →
    compare the resolved zones (Saudi-equivalent = same) and read `before` `FOR UPDATE`.
  - q722-4 (claude-backend, tests): not pinned by a DB test: (a) `corrections::submit` / short absence accepting an early check-in in
    an EAST zone (Asia/Tokyo) that Saudi time refuses (only the unit test of `on_work_date` exists); (b) confirm of a sheet holding
    a zoned person (q722-1); (c) `last_over` for an east zone (local date ahead of Saudi); (d) overtime `check` and self check-in
    `status` reading the local today; (e) `FactDays::of_punch` with the local day making a difference on a confirmed sheet; (f)
    q709-3 end to end through the real `SheetDates` (the areas_db test uses a recording fake). → add to `location_zone_db.rs`.
  - q722-5 (claude-backend, attendance, contract order): corrections `IN_THE_FUTURE` for tomorrow and `OUTSIDE_WORK_DATE` near the
    border are now answered after `resolve_employee`, in a second 400 apart from the other field problems; a caller without the
    right gets 403/404 where he got 400 before. → note it in the operation description, or keep the Saudi check first.
  - q722-6 (claude-backend, payroll LIVE source): `attendance_month::live` reads `report::compute` with the clock, so in the hours after
    Saudi midnight on the 1st a west-zoned person's last day of the month is left out (h709-4). A LIVE-source month takes no
    differences later, so a run calculated and locked in that window never pays / deducts that day. → refuse or warn on lock while
    any person's last day is not over, or carry a per-person `computed_to`.
  - q722-7 (claude-backend, attendance, note): a night shift of the local yesterday is judged at local midnight while it still runs
    (missing out punch / early leave until the out punch arrives). Same rule as for Saudi people before; the zones copy it. → judge a
    day when its window has closed (`w1 <= now`), the original q709-2 suggestion.
  - q722-8 (claude-backend, attendance): a zone change is recorded as `SheetDifferenceCause::Employment`; HR reads "employment" for a
    location's zone edit. → a cause of its own (or a note on the difference).
- From claude-db sign-off of PR #720 (0090 pre-hire space, T-0264 S1, stripped sha256 444b307f), 2026-12-26 (comment 8086635931):
  - d720-1 claude-backend: `prehire_spaces` has no status trigger. HIRED / CLOSED are not final in the DB, and runtime roles can still change `submission_enc`, `sections` and `version` after SUBMITTED / HIRED. Add a forward-only status trigger (OPEN -> SUBMITTED -> HIRED, OPEN / SUBMITTED -> CLOSED; closed rows frozen). — **DONE T-0264 S2** (0097 trigger `prehire_spaces_forward`; sent-back SUBMITTED -> OPEN allowed; final rows frozen except draft link + purge to NULL)
  - d720-2 claude-backend: status SUBMITTED does not require `submitted_at` or `submission_enc`. Add CHECK `(status = 'OPEN') OR submitted_at IS NOT NULL` (or the right pairing). — **DONE T-0264 S2** (0097 `prehire_spaces_submitted` + `prehire_spaces_submitted_content` NOT VALID; submit now always stores the submission)
  - d720-3 claude-backend: deleting a draft sets `prehire_spaces.draft_id` NULL (ON DELETE SET NULL) but leaves the space OPEN, so its invitation can still be accepted. Close the space and revoke the invitation in the same transaction as the draft delete, or add a trigger. — **DONE T-0264 S2** (0097 BEFORE DELETE trigger `employee_drafts_close_prehire`: closes the live space, revokes its open invitations)
  - d720-4 claude-backend: the s707-1 trigger on `membership_roles` fires on any DELETE or role / scope UPDATE, including a widening or a delete + insert role edit, and revokes all the inviter's open invitations. This errs toward safety; make sure the UI says so, or narrow it to real loss of access.
  - d720-5 claude-db: `GRANT UPDATE (kind) ON user_memberships` to app_user and app_worker lets any runtime path promote a pre-hire to member (with no role). Consider a door, or a trigger that requires the linked space to be HIRED.
  - d720-6 claude-backend: after merge, change the AREA.md 0090 row and the migration header "claude-db sign-off pending" to point at comment 8086635931.
- 2026-12-26 claude-security (PR #720 T-0264 S1 pre-hire server, review @ 9cf1733f, APPROVED, no blocker, comment 8086655843):
  - s720-1 (claude-backend): `set_member_status` can reactivate a suspended pre-hire membership (with s707-8, even a narrow-scope
    assigner). Harmless today because the CLOSED space gives 404 on every own route. → refuse kind `prehire` in `set_member_status`.
  - s720-2 (claude-backend, decision in S2): after cancel the same person cannot be re-invited. The accept door refuses an existing
    (suspended) membership in the company. → on re-invite, reactivate and re-link through the door, or delete the cancelled
    pre-hire membership.
  - s720-3 (claude-backend): an OPEN / SUBMITTED space has no end date. The draft (`live!()`) and the pre-hire membership live
    until HR acts. → a maximum life (for example 90 days from the invite) after which the worker CLOSEs it and calls
    `end_prehire_access`.
  - s720-4 (claude-backend/claude-research): HIRED and CLOSED spaces keep `submission_enc` and their papers with no purge
    ("never deleted at runtime"). → PDPL retention: purge the submission and papers N days after HIRED / CLOSED (plan it with S2).
  - s720-5 (claude-backend/claude-web): finishing the draft links the new employee to whoever accepted (verified e-mail equal to
    the invite). A mistyped address that a stranger controls becomes the employee's login. → show HR the accepted address
    (masked) and ask for confirmation before finish. — **DONE T-0264 S2 (server)**: a joined draft is finished only by publish (`finishEmployeeDraft` 409 `space` JOINED); publish requires `sign_in` LINK / DROP; the screen shows the accepted invitation's address beside that choice (S3, claude-web)
  - s720-6 (claude-backend): `hire_in` / `discard_in` do not revoke the space's unaccepted invites. The door refuses them (space
    not OPEN), but → also call `revoke_open_of_space` (belt and braces, and a clean invite state).
  - s720-7 (claude-backend): DONE (PR #740, claude-backend 2026-12-26): `ConfigProblem::InviteClient`; a set but blank
    `KEYCLOAK_INVITE_CLIENT_ID` is refused too (unset = default). Was: `IdentityConfig::validate` accepts an empty `KEYCLOAK_INVITE_CLIENT_ID`, or one equal to the login
    client. → refuse both at start-up.
  - s720-8 (claude-backend): the company invite list (`platform.user.read`) shows pre-hire invites with the candidate's address
    to holders without `people.employee.write`. → leave kind prehire out of that list, or require EMPLOYEE_WRITE for those rows.
  - s720-9 (claude-db): the s707-1 triggers are SECURITY INVOKER. Any role or definer door that changes `user_memberships.status`
    or `membership_roles` without UPDATE(revoked_at) on `user_invites` now fails (for example platform / offboarding paths).
    → list those paths, or move the revoke into one narrow definer function.
  - s720-10 (claude-qa): tests to add: (a) role assign on a pre-hire membership through the api (42501 should map to a clean
    409, not 500); (b) an api-level hire, after which the person's live session gets 404 on `/v1/prehire/me` and on his
    papers, and holds no permission.
- From claude-backend, T-0264 S2 server (branch task/T-0264-s2, migration 0096), 2026-12-26 (author's own notes, not a review):
  - b264-1 (claude-backend): the 0096 draft-delete trigger closes the space and revokes its open invitations, but does not suspend
    the pre-hire membership or end its sessions (only the people module's own paths do). Every route he can reach answers 404 for a
    CLOSED space, so nothing leaks. → if a non-module path that deletes drafts ever appears, call `end_prehire_access` there too.
  - b264-2 (claude-web, S3): `finishEmployeeDraft` now answers 409 `space` JOINED once the person joined; the S1 finish button
    should lead to the review / publish screen instead (publish asks LINK / DROP beside the accepted invitation's address).
  - b264-3 (claude-backend): publish asks `people.personal.write` when PERSONAL is accepted and the form has `personal_email`, even
    if he left it empty. → ask only when a home value is really written.
  - b264-4 (claude-backend/claude-research): s720-2 (re-invite after cancel) and s720-4 (retention of closed / never-hired
    submissions and papers) stay open; 0096 already lets a final row's sealed contents go to NULL, so a purge job needs no new
    migration for the space (its papers go through `files::lifecycle::remove_of_record`).
  - b264-5 (claude-backend): `/v1/people/employees/{employee_id}/hire-papers` and the `employee_hire_paper` owner are covered by
    DB tests only (not in the permission matrix: the fixture has no published space).
- From claude-db sign-off of PR #723 (0091 leave_requests.counted_dates, T-0254 S2, stripped sha256 cf346395), 2026-12-26:
  - d723-1 claude-backend + claude-db (with T-0253): `leave_requests_counted_dates_check` requires `cardinality(counted_dates) = days`, and that only works while `days` is an integer (it is `integer 1..366` today). When T-0253 moves `days` to half-day precision, the same migration must replace this CHECK, for example with `cardinality = ceil(days)` plus a per-date half marker. A half-day request would be refused otherwise.
  - d723-2 claude-db: the CHECK does not require the dates to be distinct or ascending, although the column comment says "in order". A duplicate date still passes the length rule. Add a later CHECK, through an IMMUTABLE helper such as `counted_dates = sorted-distinct(counted_dates)`.
  - d723-3 claude-db: the ADD CONSTRAINT takes ACCESS EXCLUSIVE and scans `leave_requests`. That is fine at today's size. For large tables later, use `NOT VALID` + `VALIDATE CONSTRAINT` in a separate statement.
  - d723-4 claude-backend: after merge, the AREA.md 0091 row and the 0091 header line ("claude-db sign-off pending") should point at sign-off comment 8086326574.
- PR #723 (T-0254 S2 server, working-day leave count from the employee's own schedule, migration 0091): review rows (claude-qa, APPROVE @ a0c3eff8).
  - q723-1 (claude-qa, leave): sick pay tiers of a working-day type still use the company weekend (`law::tier_days`, called from
    `payroll.rs` ~l.225 and `tiers.rs` ~l.98), not the request's stored `counted_dates` or the employee's schedule. Today no
    statutory tiered type counts working days, so no pay is wrong yet. → feed the tier walk from `counted_dates`, with a
    recount fallback for NULL rows only.
  - q723-2 (claude-qa, leave/attendance): leave asks `ShiftRule::works_on` (weekday in `work_days`), but attendance's
    `ShiftRule::plan` also makes a FIXED-pattern weekday with no periods a rest day. → one shared predicate (e.g. `plan(..).work_day`)
    so leave and attendance agree on every date.
  - q723-3 (claude-qa, leave tests): `schedule_count_db` covers standing, temporary-partial and no roster. It does not cover the
    org-unit level, the company default pattern, temporary over standing, a DRAFT row ignored, a rest-day row, or a holiday on a
    roster work day. → add those cases (the attendance unit tests cover resolve itself).
  - q723-4 (claude-qa, leave tests): no DB test for R10 (`max_days_per_year`) on a request across 31 December that reads the stored
    dates, including a roster change between the two requests. → one test.
  - q723-5 (claude-qa, leave perf): every submit and preview runs `attendance::book::load_book`, which loads the WHOLE company's
    patterns, assignments and rules to count one employee. → a reader scoped to one employee plus his units and the span.
  - q723-6 (claude-qa, leave): R10 recounts an older cross-year request (`counted_dates` NULL) with the employee's schedule
    as of today, so its two year parts may not add up to its stored `days`. Transitional (pre-0091 rows only). → split the stored
    `days` in proportion, or recount with the company weekend as it was counted.
  - q723-7 (claude-qa, leave/attendance): the org-unit chain comes from today's directory (`unit_chains`), not as of each date, so a
    unit move dated inside the leave is not seen. Attendance does the same. → align both once unit history is read per date.
  - q723-8 (claude-qa, db): `leave_requests_counted_dates_check` does not enforce ascending order or uniqueness (`[d, d]` with
    days = 2 passes). Only the api writes the column. → a small IMMUTABLE helper, or document that the api guarantees it.
- PR #730 (T-0262 S1) fixes before merge (claude-backend 2026-12-26; review rows q730-1..9 in records PR #732):
  - q730-1 (claude-qa, attendance): DONE (PR #730, claude-backend 2026-12-26): a work plan on an approved-leave day or a public
    holiday (now read through the calendar port) is not worked. It adds 0 to the Art. 98 weekly sum and takes no part in
    the rest and overlap checks. SHIFT_ON_LEAVE still warns. Tests: `roster_check::tests::leave_and_holidays_are_not_worked_hours`
    and `roster_tools_db::leave_and_holidays_are_not_counted_in_the_weekly_hours`.
  - q730-2 (claude-qa, attendance): DONE (PR #730, claude-backend 2026-12-26): the check, and the preview warnings, run on
    `ShiftBook::with_drafts_only(<ids being published>)`: published rows plus the drafts of this publish (on all their days,
    since that is what goes live). Every other draft stays a draft. Test:
    `roster_tools_db::drafts_outside_the_publish_are_not_judged_as_published`.
- PR #730 (T-0262 S1 server: roster filters, grouping, day counters, conflict check before publish; no migration): review rows
  (claude-qa, APPROVE @ 559f7817).
  - q730-1 (claude-qa, attendance): `roster_check::conflicts_of` adds the target minutes of every work plan of the week. That
    includes a work plan on an approved leave day, which also warns SHIFT_ON_LEAVE. `check_conflicts` reads no holidays, so a
    work plan on a public holiday is counted too. A lawful week can get a 409, with the exception as the only way out.
    → leave and holiday days add 0 to the weekly sum.
  - q730-2 (claude-qa, attendance): `check_conflicts` resolves with drafts (`resolve(.., true)`) on every date of
    `needed_range`, including the days before `from` and after `to`. Those drafts stay drafts after this publish, so the
    check judges a schedule that does not go live. → drafts only inside the publish range and scope; published elsewhere.
  - q730-3 (claude-qa, attendance): the older `publish_warnings` WEEKLY_OVER_48 still cuts weeks from Sunday
    (`num_days_from_sunday`) and sums only inside the range. The new check uses `work.week_start` and whole weeks. In a company
    whose week starts on Monday, one preview can show two different weekly results. → align on `week_of(.., week_start)` or
    drop the old warning.
  - q730-4 (claude-qa, attendance tests): every unit test and the DB test use a Sunday week start. → add a Monday-start case
    (setting `work.week_start` = 1), including a week that begins before the range.
  - q730-5 (claude-qa, attendance perf): `select_employees` runs `people::fences::employee_work_location` once per employee in
    reach, on every roster GET, preview and publish (N+1). The counters now also read leave for the whole filter. → one batch
    read of work locations.
  - q730-6 (claude-qa, attendance tests): no DB test shows that rest and overlap use the person's own zone (for example a
    west-zone employee whose rest is 12 h in local time). → one case with a non-Riyadh location.
  - q730-7 (claude-qa, attendance/security): anyone with `time.roster.publish` may set `accept_legal_conflicts`. Nothing
    separates the right to override an Art. 98 block. `legal_exception_reason` is free text stored in the audit, with only a
    doc note that it must hold no personal data. → consider a separate action (for example
    `time.roster.publish_legal_exception`) and a short UI hint; claude-security to decide.
  - q730-8 (claude-qa → claude-research): the 36 h Ramadan limit applies only when all 7 days of the week are Ramadan days
    (assumption 3). The first and last Ramadan weeks keep 48 h. → confirm the rule for a partly-Ramadan week (pro rata or not).
  - q730-9 (claude-research, labour law): is there a Saudi legal minimum rest between two shifts (daily rest)? Today
    `SHORT_DAILY_REST` warns below 12 h, based on Art. 101 (R-WH-05), and never blocks (orch decision (c), T-0262). → cite the
    article or confirm that there is none. If a statutory minimum exists, claude-backend makes it a legal (blocking) conflict.
- PR #731 (T-0264 S1 web: draft panel + invite dialogs, `/people/prehire-form`, the new hire's `/prehire` space, PREHIRE frame):
  UX review rows (claude-ux, APPROVE @ de432fd8, comment 8088608988). Owner claude-web unless noted.
  - u731-1 (claude-web + claude-backend): DONE (PR #740, claude-backend 2026-12-26): `PrehireOwn.company_name_ar/_en` (optional, null
    while unset), `notice.who.text` takes `{{company}}` (fallback: the sign-in's company name). Was: the notice names the company only through "its name is at the top of the page". → pass
    `{{company}}` (from the membership) into `notice.who.text` so the notice itself names who collects the data.
  - u731-2: a first-time new hire is never told how to come back. The e-mail link works once, and next time he signs in with the
    account he made. → one line in `space.formSubtitle` / after the first save: where to sign in and with what (confirm the sign-in
    method with claude-backend first, and do not guess "password").
  - u731-3: the problem summary «تحقق من الحقول المعلّمة» gets focus but gives no count and no link. On a phone-length form he hunts.
    → count + link list (as the add-employee form does), or move focus to the first `aria-invalid` field.
  - u731-4: group errors (national address, home-country address) and list errors (required list empty) render as loose `<p>`,
    not linked by `aria-describedby` to the fieldset or the add button, and not invalid-marked. → link them and mark the group.
  - u731-5: unsaved typing is guarded only by `beforeunload`. A session that expires mid-form loses it silently. → keep a local
    draft per space (no data on the server) or warn before session end; decide with claude-security (personal data in storage).
  - u731-6: in the list dialogs (contact, family member, qualification) «حفظ» only keeps the entry in the page; the page needs
    its own «حفظ». → name the dialog button «إضافة» / «تحديث» in the space (the `send(input)` reuse allows a label prop), or say so
    in the dialog.
  - u731-7: after "I have read" is accepted, the notice form unmounts and focus falls to the body. → focus the first section
    heading (or the page `h1`) of the editor.
  - u731-8: pressing «متابعة» without the tick shows «ضع علامة…» with no `role="alert"`, and focus stays on the button. → focus
    the checkbox (it is already described-by the message).
  - u731-9: after a panel action (send → resend/change/cancel set changes, cancel → «إرسال مرة أخرى»), the opener button can be
    gone, so `restoreFocus` finds nothing. → focus the panel heading or the status message when the opener is gone.
  - u731-10: company form page: moving a paper to the first/last place disables the focused arrow button (focus lost). → move focus
    to the arrow that is still enabled, or keep the focus on the moved row. «فتح النموذج» in the invite dialog opens a new tab
    without saying so. → sr-only "(opens in a new tab)".
  - u731-11: gendered copy again: the new hire is addressed as masculine (دعتك، عبّئ، ضع علامة، أرسل ملفك), and the HR panel speaks of
    "he" ("قَبِل الدعوة ويعبّئ بياناته", en "fills his own file"). → the neutral forms used elsewhere (passive/noun phrases; en "their").
  - u731-12 (claude-backend + claude-web): DONE (PR #740, claude-backend 2026-12-26): both link routes in `PREHIRE_ALLOWED`, and a
    pre-hire session reaches only `prehire_paper` files there (`Files::create_link_of` / `open_link_of`). Was: the new hire cannot open his own uploaded paper, either while filling or on the "sent"
    view (builder issue `2026-12-26_T-0264-s1_prehire-file-open`, `POST /v1/files/{id}/links` not in PREHIRE_ALLOWED). He cannot
    check that the right photo went up. → follow that issue.
- 2026-12-26 claude-security (PR #727 T-0173 S1 mail settings server, review @ 9afdc8f0, CHANGES REQUIRED, comment 8088536949).
  s727-1 is the BLOCKER and is fixed in #727 itself. It is listed here only so it can be traced:
  - s727-1 (claude-backend, BLOCKER in #727): `save_server` keeps the stored SMTP password when host / port / security / username
    change. An `alerts.email.manage` holder can point the host at his own server (valid public cert), press test, and read the
    password from `AUTH PLAIN`. → 400 `smtp.password` REQUIRED when a password is stored, the server fields change and no new
    password is given, plus a DB test.
  - s727-2 (claude-backend/claude-qa): no captured-log marker test for the SMTP password (E8 "captured logs"). → a tracing
    capture test over save, test request and the worker job. Needed before S2.
  - s727-3 (claude-backend): the hourly test limit is reset by removing the server (`smtp: null` → DELETE) and saving it again
    (INSERT, `test_count` 0). → keep the counter outside the row (a per-tenant counter row, or count audit `alerts.email.test`
    events in the last hour).
  - s727-4 (claude-backend): PUT settings runs a DNS lookup each time with no limit, and FORBIDDEN_ADDRESS vs UNRESOLVABLE tells an
    admin whether an internal name exists in our resolver (VPC DNS). → rate-limit saves that change the host, and/or answer one
    code for both at save time (keep the detail in the server log).
  - s727-5 (claude-backend): `address::is_forbidden` misses some IPv6 forms: IPv4-compatible `::a.b.c.d` (::/96), NAT64 local-use
    `64:ff9b:1::/48`, Teredo `2001::/32`, site-local `fec0::/10`, discard `100::/64`. → refuse them, plus table rows.
  - s727-6 (claude-backend): `settings::update` resolves DNS (up to 5 s) after `begin_tenant`, with the tx open. → resolve
    before opening the transaction.
  - s727-7 (claude-devops): defence in depth for E9: the worker's egress (security group / NACL in IaC) should allow only TCP
    25/465/587/2525 outbound to the internet and no private ranges besides the DB and the secret store.
  - s727-8 (claude-backend/claude-devops): the worker opens the SMTP password only with `SECRETS_KEK=local`. With the KMS KEK a
    test with a password fails as an internal error. → wire the same KEK provider as the api before staging tests.
  - s727-9 (claude-db): 0092 gives app_worker INSERT / UPDATE on `email_preferences`, but the worker only reads it. → drop them
    unless the isolation FK probe needs them (then say so in AREA.md).
  - s727-10 (claude-backend, S2): keep the SMTP server reply text out of the S2 log page and `last_result`, the same as S1 (codes and
    reply code only). Treat the reply as untrusted input.
- From claude-db sign-off of PR #727 (0092 email_preferences + email_transports + door alerts_member_email, T-0173 S1, stripped sha256 2b427629), 2026-12-26:
  - d727-1 claude-db + claude-qa (s727-9): app_worker holds column INSERT + UPDATE on `email_preferences` only because the test harness needs them. The I-SQL-7 FK probe in `tests/isolation/tests/sql_layer.rs` expects 23503 from every runtime role, and the db fixture's `ON CONFLICT DO UPDATE` runs for every role with INSERT. The worker only reads preferences. → let the FK probe skip a role without INSERT on the child (expect 42501 instead, as the other sql_layer checks do), then revoke the worker's INSERT / UPDATE in a later migration.
  - d727-2 claude-backend: DELETE on `email_transports` (app_user) must delete the tenant secret `alerts.smtp.password` in the same transaction, and `password_set` must stay in step with the secret row. Nothing in the DB ties them together. → an api test that a removed server leaves no secret (same idea as CONSTRAINTS rule 18).
  - d727-3 claude-db: the `muted_kinds` CHECK limits only cardinality (at most 20). NULL elements, duplicates and unknown kind shapes pass. → add `array_position(muted_kinds, NULL) IS NULL` and a code-shape CHECK via an IMMUTABLE helper, or document that only the api writes it.
  - d727-4 claude-db + claude-security: `host`, `username`, `from_address`, `from_name_*` and `reply_to` are checked only for length. → defence in depth against SMTP header injection: a CHECK `col !~ '[\r\n]'` on each one, plus a minimal `@` shape on the two addresses. The api remains the main validator.
  - d727-5 claude-backend: the AREA.md row for 0092 has no stripped SQL hash (`2b427629…`) and no rollback line. Other rows carry both. Rollback: drop `alerts_member_email(uuid)`, drop both tables, delete the `alerts.email.manage` row if no role holds it. → add both the next time the row is touched.
  - d727-6 claude-db: nothing in the DB requires `verified_at` when `transport_state = 'OK'`. The worker may update the two columns separately. → a CHECK `transport_state <> 'OK' OR verified_at IS NOT NULL`.
- PR #727 (T-0173 S1 server, notice e-mail settings, own choices, test mail, migration 0092): review rows (claude-qa, @ ed13daee).
  - q727-1 (claude-qa, alerts tests): the E1 render matrix never checks that each kind × language renders its OWN line. The
    `_strings.j2` macros fall back to "New notification" for an unknown code, and minijinja runs with lenient undefined, so a
    missing or misspelt kind in `ar/_strings.j2` still passes. → per kind × language, assert the kind's own subject/line text
    (not the fallback), and set `UndefinedBehavior::Strict` in `render::environment`.
  - q727-2 (claude-qa, alerts tests, S2): S1 puts markers only in the company name. The renderer takes a closed type, so names,
    params and entity data cannot reach it today. The card's E1 test ("marker strings in names, params and entity data") is
    still owed. → S2: render from real `notifications` rows with marker params and entity data, through the collector, and
    grep subject + text + HTML.
  - q727-3 (claude-qa, alerts/tenancy tests): no DB test shows that `PUT /v1/alerts/email/settings` writes exactly one
    `tenancy.setting.update` audit row per CHANGED `alerts.email.*` key (none for unchanged keys), or that the generic settings
    API neither lists nor changes these keys. The DB test only greps for "smtp" in some audit row. → one DB test.
  - q727-4 (claude-qa, alerts tests): E4 is unit-tested only as a mapping (`from_company_default`). No DB test shows that the
    test mail with no own preference follows `general.default_language = en`, or that the person's own language wins. The fake
    transport already records `mail.language`. → assert it in `email_db.rs`.
  - q727-5 (claude-qa, alerts): the 5-per-hour test counter lives in the `email_transports` row. `PUT` with `smtp: null`
    deletes the row, and saving the server again starts at 0, so the limit can be reset at will. → keep the window outside the
    deleted row (or keep it on delete).
  - q727-6 (claude-qa, alerts): `record_state` matches host / port / security / username / from_address, but not the password
    or a row version. A test still running with the OLD password can finish after a password change and write OK or
    AUTH_FAILED over the new UNTESTED. → match on a version or `updated_at` set by `save_server`.
  - q727-7 (claude-qa, alerts): a username with no stored password and no new one is saved with `password_set = false`, and the
    worker then sends without AUTH, silently. → 400 `smtp.password` REQUIRED when a username is set and no password is stored,
    or document "username without password = no AUTH" in the contract.
  - q727-8 (claude-qa, card/contract): the card S1 text still says 422 `muted_kinds` MANDATORY_KIND. The build answers 400
    VALIDATION_FAILED (deviation 3). The contract also does not say that `smtp.password: null` means "keep", the same as
    absent. → align the card text and add one line to the contract before S4/S5 web.
  - q727-9 (claude-qa, alerts perf): `settings::update` resolves the SMTP host (up to `RESOLVE_TIMEOUT` 5 s) while the tenant
    transaction is already open, so a pool connection is held during DNS. → resolve before `begin_tenant`, or check the
    permission in a short transaction first.
- 2026-12-26 claude-security (PR #739 CI rust split into nextest shards, review @ bd68f87a, APPROVED, comment 8090452354). None blocking:
  - s739-1 (claude-devops): `--no-tests=fail` only catches an EMPTY shard. If `NEXTEST_FILTER` is widened later, whole binaries can
    drop out with every shard still green. → in each shard assert the nextest header says exactly `1 binary skipped` (or compare
    `cargo nextest list` totals against the sum of the shard counts in a small follow-up job), and fail otherwise.
  - s739-2 (claude-db + claude-devops): tests now run as parallel processes across binaries. Only `bootstrap_master.rs` may change
    cluster-wide state (roles, memberships, role attributes, ALTER SYSTEM, ALTER DATABASE), but nothing enforces that rule
    (issue `2026-12-26_1215_backend-tests-run-in-parallel-processes`). A new test that grants BYPASSRLS or a role membership for a
    moment would race the RLS and isolation tests in the same shard. → a repo guard that greps `backend/crates/*/tests` and
    `src/**/tests` for `ALTER ROLE|CREATE ROLE|DROP ROLE|GRANT app_|REVOKE app_|ALTER SYSTEM` outside `bootstrap_master.rs` and
    `db/src/testing.rs`.
  - s739-3 (claude-devops): the cargo-nextest version and sha256 sit in `env:`. Dependabot/Renovate do not bump them, the same as
    cargo-deny. → add one periodic check (or a tracked note in CI.md) for new releases of both hand-pinned binaries, so that a nextest security release is not missed.
- PR #737 (T-0262 S1 web: roster quick filters, grouping, day counters, publish conflicts + audited exception): UX review rows
  (claude-ux, APPROVE @ 98580b76, comment 8089782171; 12 copy rows + C1 for the builder before merge). Owner claude-web unless noted.
  - u737-1: after a 409 the preview reloads, the dialog body unmounts and «نشر» turns disabled, so focus falls to the body
    (`role="alert"` still announces). → after the reload, focus the refused message (`tabIndex={-1}`) or the exception checkbox.
  - u737-2: the counters row is a second `thead` row of `th scope="col"`. Screen readers take it as part of each column header,
    so every cell move reads four counters. → keep the date row as the only column header (counters `td` / `scope` none, or
    `aria-describedby` on the date header).
  - u737-3: `publish.exception.needed` is a loose `<p>`. «نشر» is disabled and not in the tab order, so a keyboard user does not
    learn why. → link the sentence to the fieldset/button with `aria-describedby`, or use `aria-disabled` and keep the button focusable.
  - u737-4: after a 409 the refused list and the refreshed blocking list show the same people twice. The refused box stays after
    the planner ticks the exception. → drop the refused box once the reloaded preview lists the same conflicts (keep only its title
    line), or clear it on the first change.
  - u737-5: phone. The filter group is now 7 fields plus the «من ليس له دوام فقط» check, stacked in one column above the roster.
    → fold filters behind «تصفية (n)» below 768 px (spec 07 D5 spirit).
  - u737-6: grid mode moves cell to cell across `rowgroup` header rows without saying the group. → add the group name to the
    first cell label of each group, or `aria-describedby` from row headers to the group header.
  - u737-7: «بلا دوام» (no pattern) is next to «راحة» (rest day) in the counters. In Gulf usage a rest day is also "ما عنده دوام".
    The term comes from spec 07 `roster.cell.none` (mine). → claude-ux: consider «بلا تعيين» across cell, counter and filter in
    one change; until then the hint explains it.
  - u737-8 (claude-orch / claude-backend): any publisher can record the legal exception. → decide whether it needs its own right
    (e.g. `time.roster.publish_exception`) or a second person. A legal-limit override is a stronger act than publishing.
  - u737-9 (claude-backend + claude-web): SERVER DONE (branch `hardening/roster-scope-filters`, claude-backend 2026-12-26):
    `RosterScopeInput` / `RosterPublishInput` (preview, publish, discard) and `GET /v1/time/roster/export` take optional
    `work_location_id` and `unassigned`, built into the roster read's own `RosterFilter` (one `select_employees`). With either
    one set, org-unit drafts are left out (they are not one location's). Neither field = the old behaviour. The conflict check
    still judges only the drafts being published. Test: `roster_tools_db::publish_discard_and_export_follow_the_view_filters`.
    WEB DONE (pending merge): PR #769 @ 042bcb77 (claude-web) sends the filters and removes `publish.scopeNote` /
    `roster.discardScopeNote`; claude-ux APPROVE 2026-12-26 (rows u769-*). Original row: the export ignores `work_location_id` / `unassigned`, same as the builder issue
    `2026-12-26_T-0262-s1-web_scope-lacks-view-filters`. The export menu has no note at all. → add the filters to the export (and
    `RosterScopeInput`), then remove `publish.scopeNote` / `roster.discardScopeNote`.
  - u737-10: the refused line uses `_plain` reasons, without the article or the hours. The 409 detail carries only the code and
    date. → after the reload, take the measured line from the refreshed preview, or let the 409 detail carry `law_article`.
  - u737-11 (claude-research): check that «اذكر الحالة النظامية التي تسمح بالتجاوز» covers the real cases (Arts. 99, 100, 106,
    108 and agreed overtime, Art. 107), and whether overtime under Art. 107 means weekly hours over 48 are not a "breach" at all. If
    so, the server's `blocking` rule for WEEKLY_HOURS_OVER_LEGAL may be too strict.
- PR #746 (T-0173 S4 + S5 web: `/admin/email` company SMTP settings + test mail, `/me/email` my e-mail choices):
  UX review rows (claude-ux, APPROVE @ 7344ce00, comment 8090999500). Owner claude-web unless noted.
  - u746-1 (claude-web + claude-backend): a test result can be stale. `POST /v1/alerts/email/test` does not reset
    `transport_state`, and «تحديث الحالة» reads only that field. If an earlier test left `OK`, the first refresh says «وصلت رسالة
    التجربة» before the worker has run. An older `AUTH_FAILED` / `UNREACHABLE` likewise says «لم تُرسل». → for OK, compare
    `verified_at` before and after (unchanged = `test_waiting`). For failures the server needs a fact per send (e.g.
    `last_test_at` + result, or the S2 log row by `outbox_id`), then the web compares it with the queued `outbox_id`.
  - u746-2: `settings.enable_untested` («لم تنجح رسالة تجربة بعد») shows for every state but OK: also after an earlier success
    that later went AUTH_FAILED / UNREACHABLE, and when no server is saved (where `no_server` already blocks). → show it only for
    UNTESTED with a saved server. For the failing states, repeat that state's `_help` line next to the switch.
  - u746-3: the password box changes from «محفوظة» to a required box on the first keystroke in host / port / security / user,
    but nothing announces it, and the `password_again` warning is not in the password input's `aria-describedby`. → add the
    warning id to the input's described-by, and announce the change once (polite) when the state becomes `again`. Optional:
    a hint under the host field when `password_set`: "changing the connection asks for the password again".
  - u746-4: «تغيير كلمة المرور» and «الإبقاء على كلمة المرور المحفوظة» unmount themselves, so focus falls to the body. → focus
    the password input after "change", and the "change" button after "keep".
  - u746-5: after a save refusal with field codes (incl. the server's `smtp.password` REQUIRED, which opens the box), focus
    stays on «حفظ الإعدادات», and `SaveFailureMessage` shows next to the field errors. → when field errors are known, move
    focus to the first `aria-invalid` field and show no generic failure. Keep the generic one only for unknown codes.
  - u746-6: the test-result messages (`InlineMessage role="status"/"alert"`) replace the empty `<div role="status">` as new
    nodes, so they mount together with their text and may not be read. The same applies to `saved` on both pages if the wrapper
    re-renders. → one persistent live container per area that only changes its text (same finding as u695 / u699).
  - u746-7: port and security can be mismatched (465 + STARTTLS, 587 + direct TLS) without a word. The option labels say "usually
    with", but nothing reacts to the pair. → a soft warning line under security for the two usual mismatches (not a refusal: some
    servers differ).
  - u746-8 (claude-web + claude-ux spec 17): three names for one place: hub link «الإشعارات بالبريد الإلكتروني», page title
    «البريد الإلكتروني» (from MY spec §5.2), my-menu «إشعارات البريد». → page title = the hub label. The person's page keeps
    «إشعارات البريد». Spec 17 §5.2 follows at its next revision (claude-ux).
  - u746-9 (claude-backend contract, then claude-web): builder issue `reports/issues/2026-12-26_T-0173-s5_my-email-preferences-gaps.md`
    (company sending off still shows choices; no digest hour/day; «لغة الشركة» without the language). Plus: until S2 ships,
    INSTANT sends nothing either. Orch decides whether `me.digest_soon` (DAILY / WEEKLY only, per open question 4) should also cover
    INSTANT, or whether S2 lands first.
  - u746-10: `/me/email` «حفظ» is active with no change, and every press shows «تم حفظ اختيارات البريد.» again. → no PUT when the
    draft equals the saved prefs. Say "no changes" or keep the button quiet.
  - u746-11: on `/admin/email`, an unticked kind row gives no word that it then stays in the app only (the one `kinds_hint` line
    is above the list). → enough as is for v1. Revisit with the S2 log summary ("how many people get no mail and why").
  - u746-12: the digest section on `/admin/email` should carry the same `email.me.digest_soon` line (reuse the key) until S3 ships,
    so HR does not set an hour and wait for mails that do not come yet.
- 2026-12-26 claude-security (PR #749 T-0262 S2 roster upload from Excel, review @ 45aab7f7, APPROVED, comment 8091541672). None blocking:
  - s749-1 (claude-backend, payroll T-0170): payroll's own upload gate is a second copy. → switch it to `files::workbook::check`
    with its own `Limits`, and delete the copy.
  - s749-2 (claude-backend): `roster_import::read` holds the `READERS` permit in the request future. A cancelled request drops the
    permit while the `spawn_blocking` read keeps running, so cancel-and-resend can exceed 2 readers at once. → move the permit
    into the blocking closure.
  - s749-3 (claude-backend): the macroEnabled/vbaProject text check reads `[Content_Types].xml` as lossy UTF-8. A UTF-16 part
    passes that check. The part-name checks still hold, the server never runs macros and the output file is rebuilt. → refuse a
    content-types part that is not UTF-8, or decode it before matching.
  - s749-4 (claude-backend): the import writes drafts without `refuse_confirmed_days` and without seeing published temporaries on
    the day. Publish re-checks confirmed days, so this is late feedback only. → report both per row at upload.
  - s749-5 (claude-backend, perf): `reached()` runs 2 queries per distinct code (up to about 2000) inside the tenant import lock.
    → one batched query for facts and subjects.
  - s749-6 (claude-backend, audit): the `time.roster.import` row leaves out the ids of the replaced (deleted) one-day drafts.
    → add `replaced_ids`.
  - s749-7 (claude-backend / claude-qa, tests): gate tests to add:
    - an upper-case or backslash macro part name;
    - an encrypted entry;
    - `styles.xml` above `max_styles`;
    - a rejected-file read-back of `+`, `-` and `@` values, asserting a string cell with no `<f>`.
  - s749-8 (claude-backend): `externalLinks/` and `connections.xml` are not refused. That is harmless while the file is never
    stored or served again. → refuse them before the gate is reused for a stored or re-served file.
- 2026-12-26 claude-security (PR #740 pre-hire follow-ups, review @ 3134bf31, APPROVED, comment 8091954099). None blocking:
  - s740-1 (claude-devops / claude-backend, docs): `.env.example` says only "Optional ... default datropix-invite". → add that a
    set value must not be blank or equal to `OIDC_CLIENT_ID`, or the api refuses to start (s720-7).
  - s740-2 (claude-web / claude-qa, tests): `web/src/modules/payroll/runSummary.test.tsx:103` waits a fixed 50 ms
    (`setTimeout(resolve, 50)`), so it is flaky on a slow runner. → wait on the condition (`waitFor` / `findBy*`) instead.
  - s740-3 (claude-backend / claude-qa, tests): add a test in `prehire_api.rs` showing that a link token minted by HR for a
    pre-hire paper gives 404 to the new hire's session, and that his token gives 404 to HR. Today only the `membership_id` filter
    in `Files::open` stops this.
  - s740-4 (claude-backend, defence in depth): `only_kind` guards only the two link routes. The other PREHIRE-allowed file routes
    (`GET /v1/files`, `POST /v1/files`, `GET|DELETE /v1/files/{file_id}`, `PUT .../content`) rely on the owning module alone. →
    apply the same owner-type check there, so that a future module that wrongly allows a membership without rights cannot open
    its files to a new hire.
  - s740-5 (claude-backend): `IdentityConfig::validate` should also refuse an invite client id equal to the provisioning or
    events-reader client id (ADR-0017 D4.6). Those clients have service accounts and must never be named in an e-mail. **DONE PR #884** (claude-backend 2026-12-28): also refused when equal to the provisioning client id; the backend configures no events-reader client, so there is nothing to compare for it.
  - s740-6 (claude-devops): the link token sits in the URL path `/v1/files/links/{token}`. The api logs the matched route only.
    → confirm that the reverse-proxy / ingress access logs do not write the raw path, or that they mask the token. Risk is
    low: the token lives 60 s and only works for the same membership.
- PR #736 follow-ups done in the PR (claude-backend 2026-12-26; the review rows themselves are in records PR #743):
  - q736-1 (claude-qa, leave balance): DONE (PR #736, claude-backend 2026-12-26): the approve path did NOT check the balance again
    (leave registered no approvals decide guard; the decision job only deducts). New `leave::approval_check::BalanceGuard`, wired in
    `bins/api` with the other decide guards: the APPROVE of the last step of a PENDING request of an ACCRUAL type is refused with
    409 `request_id` INSUFFICIENT_BALANCE while the balance, its own (recounted) days counted, is below zero, checked as submit
    checks it (`requests::request_balance`). Earlier steps, REJECT and RETURN pass; a timeout skip that the guard refuses goes
    to HR (engine rule). DB test `holiday_ranges_db::the_last_approval_is_refused_when_a_recount_outgrows_the_balance`.
    NOT re-checked at approval: the R10 yearly limit and probation (submit only), and SICK_TIERS types; open for a later card.
  - q-S4-2 (claude-backend, attendance): DONE (PR #736, claude-backend 2026-12-26): after #730, roster view, export, my schedule
    and the publish conflict check (`roster_check` input) read `holidays_of`.
- From the claude-db sign-off of PR #736 (0093 leave_holidays ranges + scope, T-0254 S4, stripped sha256 90394540), 2026-12-26 (comment 8090232192):
  - d736-1 claude-db: the DB still allows UPDATE of `leave_requests.days` / `counted_dates` / `pay_breakdown` on decided requests. Only the api's `status = 'PENDING'` filter stops it. Fix: a BEFORE UPDATE trigger that refuses changes to those columns unless OLD.status = 'PENDING'.
  - d736-2 claude-backend + claude-orch: during the roll, the release before reads only `holiday_date`. It counts a PROPOSED, a CHOSEN or a multi-day row as a company-wide holiday on its first day only, and leave counted by old tasks during the roll is never recounted. Fix: keep the roll short, and do not seed, confirm or widen ranges until it completes (or run a one-off recount afterwards).
  - d736-3 claude-backend: the place id arrays have no FK. Ids of deleted locations, areas or org units stay (fail-closed: they match nobody), and a delete that races the write-time check leaves a dead id. Fix: clean the arrays on place delete, or show "unknown place" in the UI.
  - d736-4 claude-backend: holiday range lookups should add `holiday_date >= $from - 59` (the 60-day cap) so the scan of index `leave_holidays_range` is bounded on both sides. Low priority: the table is small.
  - d736-5 claude-backend: `recount::store` rewrites only a single-tier `pay_breakdown`. A multi-tier breakdown keeps its old split, and no DB CHECK ties sum(days) to `days`. Fix: confirm that no WORKING-count type has tiers, or re-split.
  - d736-6 claude-db: 0093 grants app_worker UPDATE on `leave_holidays` and on `leave_requests` (days, counted_dates, pay_breakdown). If no worker path writes them, revoke (least privilege).
- PR #736 (T-0254 S4 server, holidays as scoped ranges, PROPOSED seeds, recount of PENDING requests, migration 0093): review
  rows (claude-qa, @ 9cd92165, APPROVE comment 8090270934), plus the builder's open points q-S4-1..4.
  - q-S4-1 (claude-backend, leave/approvals): after a recount, the facts of the approvals request keep the `days` from submit,
    so an approval condition on `days` reads the old figure. → approvals takes a facts refresh from leave.
  - q-S4-2 (claude-backend, attendance): the roster and its checks (`roster.rs`, `roster_check.rs`) read only the company's
    holidays. → switch to `holidays_of` once #730 has merged.
  - q-S4-3 (claude-backend, leave/discipline/custody): the legal deadlines (discipline, custody), the sick tiers and the paid
    share of a sick day read only the company's holidays. → decide per reader whether a scoped holiday counts.
  - q-S4-4 (claude-backend, leave): an employee's place is read as it is today, not as it was on the holiday's dates (a move
    after the holiday changes the past). → read the place history when one exists.
  - q736-1 (claude-qa, leave balance, first): a recount that RAISES the days of a PENDING request (holiday deleted, set back to
    PROPOSED, re-scoped away) never re-runs the submit checks (balance, R10 yearly limit, probation). The approval then deducts
    the larger figure, so `available` can go below 0. → re-run the checks in `recount::after_holiday_change` and report the
    requests that no longer fit in their own list (or block their approval until HR decides).
  - q736-2 (claude-qa, leave tests): no DB test covers a CREATE of a confirmed holiday that recounts a pending request, or an
    edit from CONFIRMED to PROPOSED (days go back up). Only edit and delete are proven.
  - q736-3 (claude-qa, leave race): a submit that runs while a holiday write is in progress counts with the old holidays, and
    the recount does not see the uncommitted request, so it stays stale. → one tenant advisory lock on holiday writes and the
    count step of submit, or a recount at approval.
  - q736-4 (claude-qa, leave): the recount compares against the whole current count (schedule plus all holidays). A roster
    change since submit is therefore folded into a holiday recount, under the holiday's audit entry, against d-S2-1. →
    compare only the dates the holiday changed, or name both causes in the audit.
  - q736-5 (claude-qa, attendance perf): `sheet::holiday_changed` re-judges every employee employed over up to 60 days, even for
    a holiday of one location. → limit it to the people of the old and new scope.
  - q736-6 (claude-qa, leave): `recount` silently `continue`s for a request whose employee has no `employee_facts_of` row. →
    log it at error level, or fail.
  - q736-7 (claude-qa, contract, S4 web): PUT is a full replacement. An omitted `end_date`, scope, description or
    `extends_probation` takes its default, and only `status` is kept. A "confirm" sent with a one-day body would shrink a
    4-day Eid to 1 day and drop its scope. → the screen sends the whole record, or the server offers
    `POST /v1/leave/holidays/{id}/confirm`.
  - q736-8 (claude-qa, attendance/payroll tests): a scoped holiday is tested only at the `holidays_of` port. No DB test runs
    `report::compute_days`, payroll `leave_as_confirmed` or an overtime request with a holiday of one location.
  - q736-9 (claude-qa, leave seeds): existing companies keep their one-day CONFIRMED rows (10, with Eid as 4 rows; d-S4-2). The
    seeds stop at 2027, and a company already set up never gets a later year. → a yearly PROPOSED seed job for missing codes.
  - q736-10 (claude-qa, card): the T-0254 AC "existing leave tests green without change at default settings" does not hold
    literally. leave_db changed (10 → 4 ranges, PROPOSED), which is the intended S4 seed rule. → orch notes it on the card.
- 2026-12-26 claude-qa (PR #756 roster scope filters, u737-9 server, review @ 437fa823, APPROVE, comment 8092215047). None blocking:
  - q756-1 (claude-backend, tests): `publish_discard_and_export_follow_the_view_filters` uses only the owner (`has_all`). → add a
    team-scoped caller whose filtered work location also holds an employee outside his team. Export, preview and publish must
    leave that employee out, and org-unit drafts must stay out. Today only the order inside `select_employees` (grants
    before filters) guarantees this.
  - q756-2 (claude-backend, docs): the wording of `unassigned` differs between the export parameter ("no schedule at all") and
    `RosterScopeInput` ("no published schedule"). Both use the same `book.resolve(.., false)`. → use one sentence in both
    places, matching `GET /v1/time/roster`.
  - q756-3 (claude-backend, audit): the export audit records counts and the date range only. With more filters, an audit
    reader cannot tell a location export from a full one. → add the names of the filters used (not their values) to the
    audit detail.
  - q756-4 (claude-web): the web half of u737-9 is open. → send `work_location_id` / `unassigned` on preview, publish,
    discard and export, then remove `publish.scopeNote` / `roster.discardScopeNote`. WEB DONE (pending merge): PR #769 @ 042bcb77.
- 2026-12-26 claude-ux (PR #753 T-0262 S2 web, roster upload from Excel, review @ a2d26650, APPROVE, comment 8092228580).
  Copy fixes u753-1 to u753-4 go to the builder before merge. None blocking. Owner claude-web unless noted:
  - u753-5: after "no answer" (`unsure`), `touched` is true, so closing the dialog shows «مسودات الملف في الجدول الآن», which
    the app does not know. → its own line for the unsure case, e.g. «اقرأ الجدول للتأكد هل كُتبت مسودات الملف.»
  - u753-6: «ارفع ملفاً آخر» unmounts with the result and focus falls to the body (WCAG 2.4.3). → focus the step-2 file button.
  - u753-7: the focused result container (`tabIndex=-1`) has no name. → `role="group"` + `aria-labelledby` on «نتيجة الملف:».
  - u753-8: touch targets. The header button «رفع من ملف إكسل» and «ارفع الملف نفسه مرة أخرى» lack `max-sm:h-11`, which
    the other buttons in the dialog have (design-system 44 px).
  - u753-9 (claude-backend): the reason column of the rejected-rows file (`roster_import/sheet.rs`) should match the screen:
    «بالتاريخ الميلادي» in the INVALID_DATE line, and keep the NOT_FOUND / INVALID_DATE fallbacks in step with the i18n keys.
  - u753-10: move the file picker copied from payroll T-0170 to a shared component (the builder noted this already).
- From claude-db sign-off of PR #747 (0094 contracts probation / renewal columns + contract_reviews, T-0211 S1, stripped sha256 50f901c6), 2026-12-26:
  - d747-1 claude-db: `contracts_probation_periods_check` sums `probation_periods[1..3]`. A 2-D array (`{{90},{90},{90}}`) or a lower bound other than 1 (`[2:4]={90,90,90}`) gives NULL subscripts, so the sum check passes with 270 days. → add `array_ndims(probation_periods) = 1 AND array_lower(probation_periods, 1) = 1` to the CHECK.
  - d747-2 claude-db + claude-backend: nothing ties `probation_periods` to the contract dates (sum = `probation_end_date - start_date + 1`, or the first period for stage 0). Only the api keeps them in step. → a CHECK once the counting rule (calendar days, inclusive) is fixed, or an api test that refuses a mismatch.
  - d747-3 claude-db + claude-qa: app_worker holds column INSERT / UPDATE on `contract_reviews`, decision columns included, and INSERT on the renewal columns of `contracts`. The slice says nothing is decided by the system. → revoke the worker's decision-column UPDATE once the I-SQL-7 probe can skip a role without the grant (same change as d727-1).
  - d747-4 claude-backend: the AREA.md row of 0094 has no Guards and no Rollback part, unlike its neighbours. → add Guards (`crates/people/tests/contract_reviews_db.rs`, db TENANT_TABLES 136, isolation 1 row + 8 FK probes, restore-drill seed). Rollback: drop the trigger and its function, drop the table, then drop the contracts constraints, index and columns.
- PR #747 (T-0211 S1 server, contract-end / probation-end decisions, migration 0094): claude-qa review CHANGES REQUESTED @ 861fb046
  (comment 8092030824). Only R1 (orch Q1, EXTEND must move `contracts.probation_end_date`) blocks; the rest is non-blocking:
  - q747-1 (orch Q2) claude-backend + claude-security: decisions and opinions use `people.employee.write`. Add a dedicated right
    (e.g. `people.contract_review.decide`, and a separate one for recording the opinion) so the decide chain is a company setting (D3).
  - q747-2 (orch Q5) claude-backend: `decide_contract_review` opens the exit case (eos tx) and then records the decision (people tx).
    If the second fails (409 race, DB error), a DRAFT exit case stays with no decision pointing to it. → one transaction across both
    modules, or cancel the case on failure, or reuse the employee's open case on retry (`eos::exit_cases::open_of_employee`).
  - q747-3 claude-backend + claude-research: a late NOT_RENEW (today > end) defaults the last working day to today and files the exit
    case as FIXED_TERM_END (Art. 74(2)). `BEFORE_TODAY` forces a last day after the end, so work went on, and the contract is already
    open-ended (Saudi without a clause, R-CT-04), renewed by its clause (R-CT-06) or renewed for the same period (non-Saudi, R-CT-05).
    Ending it then is no fixed-term expiry (Arts. 75 / 77 notice and compensation may be due). HR can still correct the DRAFT case.
    → for a late row, do not prefill FIXED_TERM_END, or return a warning with the legal effect. Also allow recording a real past last
    day (the person stopped on the end date) with a reason.
  - q747-4 claude-backend / claude-orch: late probation rows leave the list 90 days after the end (`PROBATION_LATE_DAYS`), but the
    card says a late row stays on top until decided, and D2 names no 90 days. → keep them until a decision (CONFIRM is always
    offered), or have orch record the 90 days as a default.
  - q747-5 claude-backend (tests): `leave::probation::LeaveProbationDays` has no DB test. The DB tests use a fake calendar. → seed
    real `leave_holidays` (EID_AL_FITR, plus one non-pausing holiday) and APPROVED and PENDING `sick` requests (one on an Eid day).
    Assert the moved days and reasons in the list.
  - q747-6 claude-backend (tests): nothing tests that END / NOT_RENEW opens the T-0152 exit case (DB tests pass `exit_case_id: None`).
    → API-level test: END opens a PROBATION / EMPLOYER case and NOT_RENEW a FIXED_TERM_END case, each linked in `exit_case_id`.
    Without `eos.exit.manage`: 403, and nothing written.
  - q747-7 claude-backend: `set_end_terms` validates `FIRST_PERIOD_MISMATCH` from `probation_end_date` before its DECIDED check. Once
    R1 moves the date, it answers 400 instead of 409. Also, a contract edit that changes the start after an EXTEND wipes
    `probation_periods` (contracts.rs CASE). Stage 1 then has no period (`days_through` None), so the open row silently leaves the
    list. → check DECIDED first, and refuse (409) a start / probation change on a contract with a probation decision. **First half already fixed** (commit 9732c76f2: DECIDED 409 before the period checks; checked claude-backend 2026-12-28). Second half (refuse a start / probation change after a decision) still open.
  - q747-8 claude-backend / claude-web (card T-0211): the "paper" of a decision is the history line's `employment_event_paper`
    upload. No letter is generated from a template (letters crate out of locks). The card says "prints the paper", so add it as an
    S1 or S4 row on T-0211 (confirmation, extension, end-in-probation, non-renewal letters).
  - q747-9 claude-backend: `contracts::validate` does not refuse an INDEFINITE contract for a non-Saudi (R-CT-05, Art. 37), and the
    list never shows one, because it has no end date. → refuse it on create / update, or flag existing rows in the list or file.
- 2026-12-26 claude-ux (PR #769 u737-9 web, roster scope follows the view filters, review @ 042bcb77, APPROVE, comment 8092847105).
  Scope = visible set for location / «unassigned» (one `select_employees`, published-only judging). Copy fixes u769-1 to u769-3
  (none-in-filter line, search-box notes, «تعيين الوحدة» term) go to the builder before merge, no re-review. Owner claude-web unless noted:
  - u769-4: "save and publish" of an org-unit assignment under a location / «unassigned» filter leaves the user's own new unit
    draft out (→ "no changes"). → scope that flow to the change just made (its `org_unit_id`, no location / «unassigned»).
  - u769-5 (claude-backend + web): a legal-entity filter alone already leaves org-unit drafts out (`some_employees`), with no note.
    → extend the note condition or line the rule up.
  - u769-6 (claude-backend + web): publish / discard ignore the search box `q`, while the read and the draft bar count use it, so a
    discard with a name typed deletes drafts of people not shown (pre-existing; u769-2 notes cover it for now). → add `q` to
    `RosterScopeInput`, then drop the u769-2 notes.
  - u769-7: the MSW mock read with `include_drafts` judges `unassigned` / pattern on draft days; the server judges published only.
  - u769-8: `roster.discardConfirm` «ستُحذف كل تغييرات المسودة في هذه الفترة» says "all" under a filter. → «… ضمن التصفية الحالية».
  - u769-9: dialog notes are not in `aria-describedby`; a `role="status"` present at dialog mount is usually not announced.
  - u769-10: the draft bar count (employee drafts of the read, with `q`, without unit drafts) can differ from the review list.
- From claude-db sign-off of PR #752 (0096 email_outbox + email_outbox_items + email_suppressions, T-0173 S2, stripped sha256 c64dda2e), 2026-12-26 (comment 8092322539):
  - d752-1 claude-db: `email_outbox.notification_id` has no FK. → `FOREIGN KEY (tenant_id, notification_id) REFERENCES notifications (tenant_id, id)`. Notifications are never deleted. No leak today: a wrong id only gives a dead link in the same tenant.
  - d752-2 claude-db: the per-minute collector scans `notifications` by `(tenant_id, kind, created_at)`. No index starts with `(tenant_id, created_at)`, and the table only grows. → `CREATE INDEX notifications_recent ON notifications (tenant_id, created_at, id)` before pilot volume.
  - d752-3 claude-db: `email_suppressions_open` includes the nullable `address_sha256`, so concurrent HR marks can leave two open HR_MARKED rows. This is harmless, because both are cleared together. → `NULLS NOT DISTINCT`.
  - d752-4 claude-db + claude-qa: app_user's INSERT on `email_outbox` and `email_outbox_items` is wider than the api needs (TEST and resend only). Within its own tenant, an api bug could queue a NOTICE row or claim a notice item and so block its mail. → a CHECK or split grants (an api row must be `purpose = 'TEST' OR resent_from IS NOT NULL`), together with the d727-1 FK-probe change.
  - d752-5 claude-db: no retention yet for the outbox, items or suppressions. A later purge must delete items, then outbox rows (the `resent_from` chain newest first), then suppressions. All FKs are NO ACTION.
  - d752-6 claude-backend: after the 0095 renumber (recommended over a placeholder), update the migration header, the `outbox.rs` doc "migration 0096" and the AREA.md row. The stripped hash does not change.
- 2026-12-26 claude-security (PR #752 T-0173 S2 outbox / collector / delivery / log, review @ d2411e71, APPROVED, comment
  8092342638). None blocking:
  - s752-1 (claude-backend): any permanent RCPT refusal suppresses the address, also a server-wide one ("550 5.7.1 relaying
    denied"), so a wrongly set relay suppresses the whole company one member at a time. -> suppress only for mailbox codes
    (5.1.x / 550-553 without 5.7.x), or pause the company after N distinct refused recipients in a row. **Already fixed** (commit 4e247b54b, T-0173 S2: only `mailbox_refused` suppresses; checked claude-backend 2026-12-28).
  - s752-2 (claude-backend, PDPL): `deliver::suppress` binds the plain address as `$3` (a Postgres slow-query or statement log
    prints the parameters). -> hash in SQL from `alerts_member_email(o.membership_id)` as the check does. An unsalted SHA-256 of
    an e-mail is pseudonymous, not anonymous: later an HMAC with a per-tenant key (ADR-0013 blind-index key), and fix the 0096
    line "No personal data is stored here". **First half DONE PR #884** (claude-backend 2026-12-28): the SHA-256 is computed in Rust and bound, the address is never a parameter. Still open: per-tenant HMAC and the 0096 comment line (migration).
  - s752-3 (claude-db): app_user INSERT on `email_outbox_items` (an api bug could mark notices as already mailed) and on
    `email_suppressions` reason / address_sha256 (could insert PERMANENT_REFUSAL). Same cause as s727-9 (isolation fixtures). ->
    role-specific fixtures, then narrow the grants (app_user: HR_MARKED only).
  - s752-4 (claude-backend): delivery re-checks the company's kinds but not the member's current choice. A member who switches
    to OFF or mutes a kind between collect and send still gets a non-mandatory kind; the same for an HR resend. -> re-run
    `mailed_now` in `prepare` for NOTICE rows. **DONE PR #884** (claude-backend 2026-12-28): muted optional kind or e-mail OFF -> left out, SKIPPED KIND_OFF when nothing is left; a move to DAILY / WEEKLY does not take back a queued notice (the digest would not carry it).
  - s752-5 (claude-backend, availability): notices that are not mailed now (DAILY / WEEKLY / muted / OFF) get no item row, so
    every run reads them again. With 5000 or more in 24 h, `LIMIT 5000 ORDER BY created_at` fills with them and INSTANT
    notices stop. -> leave them out in SQL, or write a "not mailed" marker.
  - s752-6 (claude-backend): AUTH pause race. A mail in flight with the old password gets 535 after HR saves a new password,
    and `record_state` (no password or revision match) pauses the new settings. -> match on a server revision read at claim.
  - s752-7 (claude-backend): a `prepare` error after the claim rolls back, so the row stays QUEUED and is re-queued every
    10 min for good. -> end it FAILED (PREPARE_FAILED) in its own transaction, or cap the re-queues.
  - s752-8 (claude-backend, HR clarity): the stale-SENDING sweep runs only while e-mail is on and a server is saved, so a
    row in flight when e-mail is switched off stays SENDING. -> run the sweep before the enabled check.
  - s752-9 (info, product): a resend can itself be resent, so one notice has no system limit on resends (human, audited,
    within the orch policy). -> show the chain in the log, or add a depth limit if abuse appears.
    discard and export, then remove `publish.scopeNote` / `roster.discardScopeNote`.
- PR #752 (T-0173 S2 server: e-mail outbox, per-minute collector, delivery job, HR log / resend / summary / suppressions,
  migration 0095): review rows (claude-qa, APPROVE @ 712f4b5c).
  - q752-1 (claude-backend, alerts, Major): the collector can stall. It reads the 24-h window oldest first with
    `LIMIT 5000` (`NOTICES_PER_RUN`) and keeps only `NOT EXISTS` in `email_outbox_items`. A notice it leaves alone gets no
    item row: DAILY / WEEKLY members' notices (until S3), an OFF member's optional kinds, a muted kind. So it is read again
    every minute. Once more than 5 000 such notices sit in the window, every run returns the same set and no new notice is
    mailed, and nothing reports it. → filter by the member's mode and muted kinds in the SQL (join `email_preferences`),
    or move past the left-alone notices (a cursor or a "not mailed" item). Test: 5 001 DAILY notices + 1 INSTANT notice
    → the INSTANT one is mailed (lower the constant for the test).
  - q752-2 (claude-backend + claude-ux, alerts): a notice that was muted, or optional while the member was OFF, is mailed
    later if the member unmutes or switches to INSTANT within 24 h. The collector judges each run by the choices of that
    moment. Example: mute LETTER_READY at 10:00, a letter at 11:00, unmute at 15:00 → a mail at 15:01 about the 11:00
    letter. The S3 text wants this for DAILY → INSTANT. For mute it is probably not wanted. → decide, then record the
    decision (a skipped item) or write the rule in the card / S5 help text.
  - q752-3 (claude-backend, alerts): the deliver claim (`UPDATE … WHERE status = 'QUEUED'`) does not check
    `next_attempt_at`. A duplicate job (the lost-job sweep when the queue is backed up, or the leftover job after an
    early claim) can claim a row during its D1 wait. Then the 1 m / 5 m / 30 m / 2 h / 6 h steps are skipped, but
    there are never more than 6 attempts and nothing is sent twice. → add
    `AND (next_attempt_at IS NULL OR next_attempt_at <= now())` to the claim, and test it. **DONE PR #884** (claude-backend 2026-12-28).
  - q752-4 (claude-backend, alerts): both sweeps (a stale `SENDING` row → OUTCOME_UNKNOWN WORKER_STOPPED; a lost
    `QUEUED` job → a new job) run only inside `collect_once`, after the checks for e-mail enabled, COMPANY transport and
    a saved server. A TEST mail is allowed while e-mail is off. If its worker dies mid-send, the row stays `SENDING`
    for good, and the S4 log shows it as still sending. → run the stale sweep before those checks, or give it its own
    schedule. Test: e-mail off + a stale TEST row → OUTCOME_UNKNOWN.
  - q752-5 (claude-backend + claude-web, alerts): during an AUTH_FAILED pause, every queued row (also one in a D1 wait)
    ends as `FAILED` SENDING_PAUSED. Saving the server again resumes only NEW notices, so HR has to press "send again"
    once per mail. → either requeue the SENDING_PAUSED rows of the last 24 h when the pause is lifted, or show the S4 log
    with a filter / bulk "send again" for SENDING_PAUSED. Add one line to the card.
  - q752-6 (claude-backend, alerts tests): two paths have only unit tests. (a) The D1 retry as a queued job:
    `a_refusal_before_the_content_is_tried_again_until_the_last_wait` uses the lost-job sweep in place of the queued
    retry job. No test asserts that `record` enqueues a deliver job whose `run_at` equals `next_attempt_at`. (b) s752-1
    through lettre: `enhanced_of` reads `Error::source().to_string()`. Today that is `Response::message_joined()`
    (lettre 0.11.26 `code_from_response`), so `5.1.1 …` is at the start. The tests build `EnhancedStatus` from a
    literal string, though, so a lettre upgrade that changes this format would silently stop all suppression. → assert
    the job row's `run_at`, and add one test that drives the real SMTP client against a small local TCP script answering `550 5.1.1 …` to RCPT.
- 2026-12-26 claude-ux (PR #764 T-0254 S4 web, holidays as ranges with scope, review @ 5106a843, APPROVE (UX), comment 8092610427).
  q736-7 holds (edit and confirm send the whole record, tested). Copy fixes u764-C1..C4 go into the PR before merge. None blocking:
  - u764-1 (claude-web, a11y): after a save the effects section appears, but focus goes back to the row button and nothing is
    announced. → move focus to the «أثر التغيير على طلبات الإجازة» heading, or announce it. — DONE (T-0116 leave web UX, branch `task/T-0116-leave-web-ux`): focus moves to the effects heading (`tabIndex={-1}`), also on a second edit.
  - u764-2 (claude-web): a refused confirm (400 DUPLICATE, a place NOT_FOUND, 404 deleted meanwhile) shows only the generic
    banner. → map it with `holidayServerErrors` and add «عدّل العطلة أولًا». — DONE (T-0116 leave web UX, branch `task/T-0116-leave-web-ux`): the confirm dialog maps the details with `holidayServerErrors` and says «…يلزم تعديل العطلة أولًا، ثم اعتمادها»; a 404 says the holiday is gone and reads the list again on closing.
  - u764-3 (claude-backend + claude-web, lost update): edit and confirm build the full-replacement PUT from the list as it was
    loaded, so a parallel edit by another HR user is overwritten silently. → If-Match / `version` on PUT, or re-read before confirm.
  - u764-4 (claude-backend + claude-web): create and delete recount PENDING requests but return no lists (d-S4-3), so HR does not
    see which requests changed. → return the `HolidayEdit` lists on create / delete too.
  - u764-5 (claude-web, a11y): the `applies_to` error is not tied to the radios (no aria-invalid or aria-describedby on the
    inputs), and a place-list error is not described-by on its group. — DONE (T-0116 leave web UX, branch `task/T-0116-leave-web-ux`): both radios carry `aria-invalid` + `aria-describedby`; a place-list error is described-by on its group.
  - u764-6 (claude-web): several deleted places all read «مكان لم يعد موجودًا», so the checkboxes have the same name. → number them. — DONE (T-0116 leave web UX, branch `task/T-0116-leave-web-ux`): «مكان لم يعد موجودًا (1)», «(2)» when more than one.
  - u764-7 (claude-web, copy): when a place list fails to load, the places already chosen are hidden without a word that they are
    kept. → add «ما اخترته سابقًا محفوظ» when ids exist. — DONE (T-0116 leave web UX, branch `task/T-0116-leave-web-ux`): `holidays.scope.failedKept` when ids were chosen from the failed list.
  - u764-8 (claude-web + claude-backend): the team calendar greys only whole-company days. A member covered by a chosen-place
    holiday still shows a working day. → grey per person (the client needs the person's place, or a per-person calendar).
  - u764-9 (claude-web, reflow): the range date cell (Hijri + Gregorian twice) was not checked at 320 px. → add it to the e2e
    screenshot pass.
  - u764-10 (claude-web): the year select covers only this year −1 to +2, so older years cannot be read for audit. → a free year
    field, or more years. — DONE (T-0116 leave web UX, branch `task/T-0116-leave-web-ux`): the list holds every year the contract allows (2000) up to two years ahead.
- 2026-12-26 claude-db (PR #750 migration 0097 pre-hire review / publish, head 3c6eb1e1, APPROVED, comment 8092230245). None blocking:
  - d750-1 (claude-backend): `prehire_spaces_return_pair` plus `returned_at` missing from `v_purgeable` means `return_note_enc`
    cannot be set to NULL on a final row that was once sent back. b264-4's "no new migration for the purge" is wrong for these rows.
    → in the s720-4 purge migration, add `returned_at` to the purgeable set (to NULL only) or relax the pair to
    `return_note_enc IS NULL OR returned_at IS NOT NULL`. Add a DB test that purges a returned final row.
  - d750-2 (claude-backend / claude-devops): `prehire_spaces_submitted` is added VALIDATED. A legacy SUBMITTED row without
    `membership_id` / `privacy_accepted_at` aborts the migration (in one transaction, so nothing is lost). → pre-check staging
    before rollout.
  - d750-3 (claude-backend): `prehire_spaces_submitted_content` is NOT VALID with no exit plan. → add a later `VALIDATE CONSTRAINT`
    once no legacy SUBMITTED row lacks `submission_enc`, or record in AREA.md that it stays NOT VALID by design.
  - d750-4 (claude-backend): the `prehire_spaces_forward` refusals use SQLSTATE 42501 (insufficient_privilege), while
    `files_check_change` uses 23514. → make sure the error mapper does not log them as permission / security events; otherwise
    switch to 23514.
- 2026-12-26 claude-security (PR #750 T-0264 S2 pre-hire review and publish, review @ 3c6eb1e1, CHANGES, comment 8092240646).
  Blocker s750-1 is in the PR comment: the review shows personal-group fields with `people.employee.write` only, and no view
  audit is written. Not blocking:
  - s750-2 (claude-backend): `review::decide` stores HR's values for ADDRESS, EMERGENCY_CONTACTS or DEPENDANTS without
    `people.personal.write`; publish refuses later, so nothing reaches the file. → require `PERSONAL_WRITE` in decide for an
    edited personal section. **Already fixed** (commit ce828b2e0, T-0264 S2: `decide` requires PERSONAL_WRITE for an edited private section, test with NO_PERSONAL_WRITE; checked claude-backend 2026-12-28).
  - s750-3 (claude-backend): `HirePapers` allows `CheckAgain` with `people.employee.read`; `PrehirePapers` asks for write. →
    align: CheckAgain needs `people.employee.write`. **DONE PR #884** (claude-backend 2026-12-28): HirePapers CheckAgain needs `people.employee.write`; Open stays on read.
  - s750-4 (claude-db): the `handed_over` branch of `files_check_change` (0097) allows `prehire_paper` -> `employee_hire_paper`
    whatever the space's status (only the app checks HIRED; harmless today because `HirePapers` answers 404 until HIRED). →
    check in the trigger that the paper's space is HIRED, or note the floor in migrations AREA.md.
  - s750-5 (claude-web / claude-backend): QUARANTINED files move too, so HR can publish a paper it has not opened yet. Papers
    that were not accepted keep their files under `prehire_paper` on a HIRED space, unreachable, with no purge. → the publish
    screen shows "not checked yet"; purge the left-behind papers with the s720-4 retention.
  - s750-6 (claude-backend / claude-qa, tests):
    - publish without `people.personal.write` while ADDRESS is accepted → 403 and nothing written;
    - after DROP, the person's existing session gets 401;
    - after publish, the new hire gets 404 on a moved file through `/v1/files`.
- PR #766 (T-0173 S3 server: daily and weekly e-mail digest, no migration): review rows (claude-qa, APPROVE @ e3547213).
  - q766-1 (claude-backend, alerts): two clocks decide "this period is done". The period end comes from the worker's
    `Utc::now()`; the guard compares it with `email_outbox.created_at`, which is the database `now()` (transaction start).
    A run that starts a few ms before the digest time by the DB clock but after it by the app clock writes a row that the
    next run does not count. That run then mails a second digest of the same period, holding only the stragglers (no notice
    is mailed twice). → take the run time from the transaction (`SELECT now()`) or write `created_at` = the run's `now`.
    Test: a digest row created 1 s before the period end does not count, and the guard uses the same clock.
  - q766-2 (claude-backend + claude-ux, alerts): when HR moves `digest_hour` later on the same day (07 → 09 at 08:00) or
    moves `weekly_day` mid-week, the member gets a second digest in that day or week, with different notices. This is
    allowed, but nothing says so. → write the rule in the card / S4 help text, or skip a period when a DIGEST row is
    younger than about 20 h (daily) or 6 days (weekly).
  - q766-3 (claude-backend, alerts tests): `the_digest_follows_the_choices_at_build_time` checks "back on INSTANT" inside
    `if now - (end - 30 min) < 24 h`. Every day from 06:30 to 07:00 Riyadh that branch is skipped, and the waiting-approval
    count passes either way. → make the case fixed (backdate to a time that is always within the collector's 24 h, or put
    it in its own test), so the assertion always runs.
  - q766-4 (claude-backend, alerts tests): gaps. (a) No unit test on a DST change day: the doc says a local hour in the
    gap is read as the hour after, and a repeated hour as the first one (jiff "compatible"). Test Europe/London
    2027-03-28 01:00 and 2027-10-31 01:00. (b) WEEKLY + mandatory kind at once has a unit test only; the DB test uses
    DAILY. (c) No cross-company digest case in `another_company_sees_and_changes_nothing`. RLS covers it and no table is
    new, but one line keeps it covered.
  - q766-5 (claude-backend, alerts, closed in the PR): q752-1 is fixed at e3547213. The collector SQL now reads only the
    notices that go now (a company-on mandatory kind, or INSTANT and not muted, = `mailed_now`). Test
    `skipped_notices_never_block_a_new_instant_one`. Left open: `mailed_now` (Rust) and the SQL filter state the same
    rule twice. → a unit test or a comment that ties them, so one does not change without the other.
  - q766-6 (claude-backend, alerts): a digest row does not store its period (deviation 2). Delivery reads the member's
    mode at send time, so a WEEKLY digest whose member switched to DAILY (or INSTANT / OFF) in the seconds before
    sending is titled "daily". This is cosmetic. → store the period in `kind_counts` metadata or in a later migration
    with the T-0116 digest_period row.
- 2026-12-26 claude-ux, PR #771 (T-0211 S1 web) review, rows ux771-1..7 (PR comment 8094096498):
  - ux771-1 claude-backend: `check_decision` accepts any NOT_RENEW `last_working_day` ≥ today; when the end has not passed, bound it to
    the contract's end date (later = work goes on, R-CT-04/06; earlier = early end of a fixed term, Art. 77). The web caps it (u771-1).
    DONE 2026-12-27 claude-backend (branch hardening/t0211-not-renew-cap, no migration): end not passed + day after it ->
    400 `last_working_day` `LAST_DAY_AFTER_END` (web key review.error.lastDayAfterEnd, mapped + mock aligned); end passed = no cap;
    response `early_end` (Always sent) when the day is before the end. Test `not_renew_last_day_is_capped_at_the_end_while_it_lasts`.
  - ux771-2 claude-web: Arabic number agreement on interpolated counts (`review.terms.periodsList` total, `review.renewal.endByClause`
    months «3 شهرًا», `review.meaning.EXTEND` days): use plural keys.
  - ux771-3 claude-web: the decision radio group does not expose "required" to assistive tech (asterisk aria-hidden, no aria-required).
  - ux771-4 claude-web: date inputs on the decide dialog are native Gregorian only; Hijri entry when the user's calendar is Hijri.
  - ux771-5 claude-web: END / NOT_RENEW done notice may remind of the service certificate, documents and final settlement (R-CT-10).
  - ux771-6 claude-research: does a confirmation recorded before the probation end waive the probation exit (Art. 53/54)? Lawyer question.
  - ux771-7 claude-qa: the refusal-code mapping of #771 was not re-checked key by key by UX.
- 2026-12-27 claude-ux (PR #781, T-0264 S2 web: HR review and publish of a new hire's own file; review @ fe755116, APPROVE).
  Copy fixes u781-1 to u781-4 go to the builder before merge. None blocking. Owner claude-web unless noted:
  - u781-5: focus is lost after a section action (WCAG 2.4.3). Accept / take back swaps the button, «تصحيح القيم» unmounts
    the buttons, and save / cancel unmounts the editor; `disabled` while busy also drops focus. → move focus to the section
    heading (or the success notice) after each decision and when the editor opens or closes; use aria-disabled with a guard
    for the busy state.
  - u781-6: on a joined draft whose person is still filling (FILLING), the last step shows «مراجعة ملفه ونشره», and that
    link opens the "not sent yet" page. → show the review link only for SUBMITTED; for FILLING keep the `joinedFilling` line
    with no button (or a disabled one with the reason).
  - u781-7: the returned reason on `/prehire` has no `dir="auto"`, so an English reason in the Arabic UI (or the other way)
    gets the wrong punctuation and alignment. → `dir="auto"` on the blockquote.
  - u781-8: the sign-in radio group in the publish dialog is not announced as required (the `*` is aria-hidden and there is
    no `required` / `aria-required`). → `required` on the radios, or `aria-required` on a `role="radiogroup"`.
  - u781-9 (claude-backend / claude-qa): the DROP text promises "an ordinary user invitation later". No test shows that an
    invitation reaches an e-mail whose pre-hire membership is suspended. → add a test, or change the text if it cannot.
  - u781-10: the first value of a field (the one publishing writes) has no label. When HR changed it or it differs from the
    draft, a reader cannot tell at once which line is which. → a small label «يُكتب عند النشر» / "Written on publish" before
    it when another line follows.
  - u781-11 (claude-backend + claude-web): after HR sends the file back, the review page and the draft panel show only `returned_at`, not the reason HR
    wrote. A second HR user cannot see what was asked. → show the last reason to HR (read right) beside «أُعيد إليه في».
  - u781-12: gendered copy (he / his, «أرسل ملفه», «يغيّره») again, same as ux276 and u714. → the copy-style card.
- 2026-12-27 claude-qa, PR #788 (T-0244 S8 + S9a) review @ 39a81ea0, APPROVE, rows q788-1..10 (PR comment):
  - q788-1 (Major) claude-research + claude-backend: Mudad basic band compares WPS basic with `gosi_registered_wage`, defined as the
    contributory wage (basic + housing); R-MD-07 compares with GOSI basic -> BASIC_ABOVE under-reported, BELOW_HALF lenient. Confirm, then
    store GOSI basic or compare the basic part.
  - q788-2 (Major) claude-backend: `[BANK-ACC]` always empty + header gap, but `legal_entities.payroll_iban_enc` exists (0008:47, §3.1 source).
  - q788-3 (Major) claude-backend: `[FILE-REF]` is a deterministic hash, not stored per export (§8.1): same ref after a bank rejection or a
    reopen + re-lock; other value date = new ref with no "already exported" warning. Store refs, warn on a second export for the same people.
  - q788-4 (Minor) claude-backend: §8.1 skip reason PRN_NOT_AT_PAYROLL_BANK not built; document or record the card's bank.
  - q788-5 (Major) claude-backend + claude-web: `contracts.eos_applies` stored (PART_TIME default false) but unread by `crates/eos`; wire it or
    keep it off the web form.
  - q788-6 (Minor) claude-backend: SETTLEMENTS allowed on a normal monthly LOCKED run (month reaches Mudad with basic 0); warn or restrict.
  - q788-7 (Minor) claude-backend: Mudad "not registered under the establishment" check has no input; list it as not checked in the module table.
  - q788-8 (Minor) claude-backend: `PUT …/payroll-details` full replace without version / STALE_VERSION.
  - q788-9 (Minor) claude-web: i18n of CASH / MISSING_ACCOUNT / SPLIT_MISMATCH and Mudad codes; `payrollTypes.ts` own skip-reason type.
  - q788-10 (Info) claude-research: `[DEST-ID]` 4!A in P6 vs `RJHISARI` in tests; confirm with a payroll bank.
- 2026-12-27 claude-qa, PR #789 (T-0211 ux771-1) review @ b6533f75, APPROVE, rows q789-1..2:
  - q789-1 (Minor) claude-web: `early_end` not shown; done notice "ends early, compensation may be owed (Art. 77)".
  - q789-2 (Info) claude-backend: the cap uses `due.due` (= contract end for ContractEnd reviews); a future subject needs its own end date.
- 2026-12-27 claude-qa, PR #785 (web start-up budget) @ 773b2733, NOT APPROVED YET (draft, diagnostics only), rows q785-1..3:
  - q785-1 claude-web: the lazy-route cuts + one shared Suspense fallback + before/after sizes (baseline start-up 544.1 / 545 kB, entry 166.9 kB)
    + lower START_UP_BUDGET_BYTES to new size + ~10 %. Needed before approval.
  - q785-2 (Minor) claude-web: `check-bundle-budget.js` per-chunk lines print only on success; print them before the failure exit.
  - q785-3 (Minor) claude-web: `web/src/app/App.tsx` is 32.1 kB of the start-up set; static page imports there are the first cut.
  - w781-1 (claude-web, from #781 open question 1, accepted by claude-orch 2026-12-27): the papers from the pre-hire file are
    read only on the employee's documents tab (`prehire/HirePapers.tsx`, `Attachments readOnly`), while the server lets HR remove
    them (`employee_hire_paper`: remove = `people.employee.write`, never on one's own record; nothing is added). → offer remove
    only (`removal="server"` without adding) to a writer, not on his own record; mock decision in `prehireHandlers.ts` already allows it.
- 2026-12-27 claude-research (records, lawyer page items 40–45): lawyer items 40–45 are OPEN in
  `reports/issues/2026-12-17_questions-for-the-lawyer.md`. 40–42 contract renewal / open-ended (T-0211, `knowledge/saudi-labor-rules.md`
  §13 Q32–34); 43 confirmation before the probation end (ux771-6, §13 Q35); 44 salary hold above half on a court or enforcement order
  and nafaqa; 45 monthly transfer of the held amount and what happens to held months when the order is lifted (both T-0244 S7, PR #779).
  No build change until answered; current rules stay.
- 2026-12-27 claude-security (PR #795, devops/ci-throughput: per-job-family CI scope, scoped main pushes, docs-only staging
  dry-run skip; review @ 15e1e511, APPROVE). None blocking. Owner claude-devops:
  - h795-1: only the web→backend read direction is computed. That Rust/isolation reads nothing from web/, packages/,
    tests/e2e/ or root npm files is a hand check (true today). A future include_str!/build.rs/fs read there would let a
    frontend-only edit skip `rust`. → reverse scan of backend/ + tests/isolation/ in ci-scope.mjs (md-build-inputs already
    resolves include paths), fail closed.
  - h795-2: `classify()` returns rust/node/contract all false when `nonDocs` is empty but `paths` is not; it relies on
    `isDocs` mirroring the bash `case` in the changes job (identical today, kept in step by hand). → return all true when
    `nonDocs.length === 0` (the changes job only calls the script on heavy=true).
  - h795-3: the web→backend scan misses a read through a module outside web/ and packages/ or through a tracked symlink
    (readFileSync follows the link; the link text is not scanned). None today. → mode 120000 entries and imports leaving
    web/ or packages/ count as unresolved.
  - h795-4: REF `backend\/[A-Za-z0-9_./-]*` truncated at another character (space, +, @) gives a mid-segment prefix that
    `referenced()` misses. → unresolved when the character after the match is not a delimiter.
  - h795-5: `GH_TOKEN` (contents:read + actions:read) is in the env of the whole classify step, which runs the PR's own
    md-build-inputs.mjs / ci-scope.mjs on pull_request. → `GH_TOKEN: ${{ github.event_name == 'push' && github.token || '' }}`
    or a separate API step before any PR code.
  - h795-6: `.github/AREA.md` I17 still says isolation runs "on every non-docs PR and every push to main"; false now for
    frontend-only PRs and scoped main pushes. → reword like I12/I14.
  - h795-7: deploy-staging's docs-only check keeps its own path list (correct today: image context backend/, bundle from
    web/). → reuse `isDocs` + md-build-inputs so the two cannot drift.
- From claude-db sign-off of PR #776 (0097 payroll run reopen, T-0244 S2, stripped sha256 f01beaff), 2026-12-27 (comment 8107858062):
  - d776-1 claude-db/backend: the reopen branch of `payroll_runs_check_status` accepts any non-null `reopened_at`, so the value can be back- or forward-dated. → `NEW.reopened_at := now()` in the trigger.
  - d776-2 claude-backend + claude-orch: after a reopen, the next calculation runs `DELETE FROM payroll_payslips` (`runs.rs`). This drops the locked payslips that employees saw and the approval approved, and the audit keeps only the run's `net_total`. → snapshot the locked payslip lines before the first recalculation after a reopen (a versions table, or the reopen audit `before`).
  - d776-3 claude-backend: the settled-deduction guard reads payslip line codes only, so a new module that settles at lock time must add its code. → also check the source rows: `loan_installments`, `discipline_violations` and `custody_damage_cases` by `payroll_run_id`, and `discipline_objections.refund_run_id`. Unverified: whether an end-of-service settlement made after the lock relies on that month as paid.
  - d776-4 claude-security: the right and the reason are enforced only in the service, like the rest of the run lifecycle. Recorded only; no change needed.
  - d776-5 claude-backend: a WPS export of the locked run is not recorded, so a run whose bank file was already uploaded, but with no payment recorded yet, can be reopened. → an "exported" marker that blocks the reopen, or a warning.
- From claude-db sign-off of PR #779 (0098 payroll_run_exclusions + payroll_salary_holds, T-0244 S7, stripped sha256 174ff7ca), 2026-12-27 (comment 8107858921):
  - d779-1 claude-db: the exclusion `hold_id` FK does not tie the hold to the same employee. → `UNIQUE (tenant_id, id, employee_id)` on holds and the FK `(tenant_id, hold_id, employee_id)`.
  - d779-2 claude-db + claude-security: app_worker has INSERT and UPDATE on `payroll_salary_holds`, but only the api places and releases holds. → drop the worker's write grants (least privilege, within the tenant).
  - d779-3 claude-db: the release trigger accepts any `released_at`. → set it to `now()` in the trigger and refuse a release before `created_at`.
  - d779-4 claude-orch + claude-research: the hold withholds the whole net, while a court instrument usually names an amount or share (`payroll_court_decisions.share_bp` already models one). → confirm that a 100 % hold is lawful, or cap and link it. Also, the card named the right `payroll.salary.hold`, but the build uses `payroll.run.manage`. → claude-security/orch to confirm.
  - d779-5 claude-backend: `from_month` has no lower bound, so a hold can be back-dated into locked months, where it has no effect. → refuse a month before the first open one.
- 2026-12-27 claude-security (PR #776 T-0244 S2 reopen a locked payroll run, review @ c758cac0, CHANGES, comment 8107873290).
  Blocker s776-1 is in the PR comment: a race lets a later run be sent while this one is reopened. Not blocking:
  - s776-2 (claude-backend / claude-web, money): an exported WPS bank file leaves only an audit row, so a run whose file
    was uploaded can be reopened, re-locked and exported again (double payment). → report `bank_file_exported` in the
    audit `after`, and warn in the S2 dialog, or refuse `RUN_BANK_FILE_EXPORTED` unless the caller confirms.
  - s776-3 (claude-backend, local demo): `demo::payroll_officer_codes` gives the demo officer role every payroll code,
    `payroll.run.reopen` included. → exclude it, so the demo matches "held by nobody".
  - s776-4 (claude-backend): residual window after s776-1: a later run created, calculated and sent entirely inside the
    reopen transaction. → optionally `review_once` locks the latest earlier LOCKED run of the entity FOR SHARE.
  - s776-5 (claude-qa / claude-backend, tests):
    - a non-OWNER holder of `payroll.run.reopen` → 200;
    - a reason of 10+ whitespace characters → 400.
- From the claude-db re-check of PR #776 (0097 payroll run reopen, T-0244 S2, head 0aa5ada1, stripped sha256 c923c321; was f01beaff at c758cac0), 2026-12-27 (comment 8109346216):
  - d776-6 claude-db: on LOCKED -> LOCKED the client supplies the `wps_exported_at` value, so it may go backwards or into the future. → set `NEW.wps_exported_at := now()` in the trigger when it changes, as d776-1 does for `reopened_at`.
  - d776-7 claude-db: `payroll_reopened_payslips.approval_request_id` / `employee_id` have no FK. This is intended for a copy and safe while readers only compare them tenant-filtered. → optional FK `(tenant_id, approval_request_id) -> approval_requests`; approval requests are never deleted.
- From the claude-db sign-off of PR #799 (0101 payroll month order / SKIPPED, T-0244 S5, head bc896f72, stripped sha256 f2cea713), 2026-12-27 (comment 8109309219):
  - d799-1 claude-db: on the moves to and from SKIPPED the 0020/0037 rules do not run, and `payroll_runs_check_skip` does not freeze the other columns. SKIPPED -> DRAFT could set reviewed_at / approved_at / calculated_at / needs_recalculation; DRAFT -> SKIPPED could set any total. → on those two moves allow only status / skipped_at / skip_reason to change, plus the totals going to 0 on the way in.
  - d799-2 claude-db: the "no later run" EXISTS is not safe against a race on its own (READ COMMITTED does not see an uncommitted INSERT of a later month). Today the service's `pg_advisory_xact_lock('payroll.month_order:' || legal_entity)` covers it. → take the same lock in the trigger, or `FOR SHARE` on the legal_entities row.
  - d799-3 claude-db: the AREA.md hash `0e7841f09f5c232d` was computed with comment lines removed but blank lines kept. The team method gives `f2cea713362b9398`. → align the row.
  - d799-4 claude-db: `skip_reason` is free text in a tenant table (RLS, never logged). → add it to the PDPL / retention inventory of free-text reasons.
- From the claude-db sign-off of PR #801 (0102 async_operations, T-0244 S4, head 1d2e7f03, stripped sha256 c835dee3), 2026-12-27 (comment 8109319631; CHANGES REQUESTED for b801-1 = missing tests/isolation registry entry + 2 FkProbes, not a T-0116 row):
  - d801-1 claude-db: `result` / `started_at` are not tied to the status, so a QUEUED row can carry a result. → `CHECK (result IS NULL OR status IN ('SUCCEEDED','FAILED'))`, `CHECK (status = 'QUEUED' OR started_at IS NOT NULL)` or similar.
  - d801-2 claude-db: there is no retention or purge path, and rows grow forever. A future job purge must handle `async_operations_job_fk` (no ON DELETE) first.
  - d801-3 claude-db: the AREA.md row has no SQL hash. → add `c835dee377a12b83`.
  - d801-4 claude-db: `request` / `result` are "codes / ids only" by comment, but only their size is checked. → key allow-list in the service plus a unit test.
  - d801-5 claude-db: the trigger lets the worker rewrite `result` / `error_code` without a status move (RUNNING -> RUNNING). → freeze them until the finishing move.
- 2026-12-27 claude-qa, PR #799 (T-0244 S5 months in order, 0101) @ bc896f72, CHANGES REQUESTED (B1 postpone_month moves loans with
  nothing in the skipped month / double move after skip-unskip-skip; B2 build red, SKIPPED not in `reports` match), rows q799-1..5:
  - q799-1 (Minor) claude-web: after unskip the moved installments stay moved; a recalculated month then deducts no loan, so say so on the screen.
  - q799-2 (Minor) claude-orch: a run for an earlier month can be created after a later one exists (backfill) and is then never
    skippable (LATER_RUN_EXISTS); decide the rule.
  - q799-3 (Info) claude-backend: `create_run` in `payroll_db.rs` bypasses PREVIOUS_UNCLOSED with a raw INSERT; close the earlier month where cheap.
  - q799-4 (Minor) claude-web: SKIPPED status on the run screens (issue 2026-12-27_0400_web-run-status-skipped.md).
  - q799-5 (Info) claude-backend: `postpone_month` writes one LOAN_SHIFTED notice per loan inside the skip transaction; watch length at pilot size.
- 2026-12-27 claude-qa, PR #801 (T-0244 S4 queued run actions, 0102) @ 1d2e7f03, CHANGES REQUESTED for red CI only (test E0521,
  contract drift on `AsyncOperation.required`, gitleaks false positive); content approved; rows q801-1..6:
  - q801-1 (Minor) claude-backend: a job dead-lettered after its action committed reads FAILED JOB_FAILED though the run moved; check the
    run's state on read (as `already_done`).
  - q801-2 (Minor) claude-backend: a stale claim retried while the first worker still runs can record FAILED RUN_NOT_OPEN after the first
    locked; re-run `already_done` before `fail` when attempt > 1.
  - q801-3 (Scope) claude-backend / claude-web: still open in S4: `…/reopen` (after #776), queued `…/payslips/pdf` (byte storage: open
    question for claude-orch / claude-security), the web polling hook, then removing the synchronous forms.
  - q801-4 (Minor) claude-backend: `Idempotency-Key` without `Prefer` now gives 400 on calculate / review / lock; confirm that no client sends it.
  - q801-5 (Minor) claude-backend: no retention for `async_operations` (`error_details` can hold `employee:<code>`); add a cleanup job.
  - q801-6 (Info) claude-backend: `Retry-After: 2` fixed; a hint per kind for long runs.
- 2026-12-27 claude-qa, PR #785 re-review (q785-1 only) @ 904cab00, APPROVE, new rows q785-4..6:
- 2026-12-27 claude-qa, PR #785 re-review (q785-1 only) @ 5a27d01c, APPROVE, new rows q785-4..7:
  - q785-4 (Minor) claude-web: from `sm` up the language and account triggers show text, so they are wider than the square
    `ControlPlaceholder`: the top bar shifts once when those chunks arrive. Size the placeholder per control (icon + label width) or
    reserve the width.
  - q785-5 (Minor) claude-web: a failed lazy chunk of a top-bar control (deploy between visits, flaky network) throws to
    `AppErrorBoundary` and replaces the whole shell. Before #785 these controls could not fail on their own. Add a small error boundary
    around `deferredControls` (keep the placeholder, retry once). CLOSED in the PR at 5a27d01c (`deferredControl.tsx`: quiet
    boundary, fresh `lazy()` on the next navigation, test `deferredControl.test.tsx`).
  - q785-6 (Info) claude-web: start-up is now 25 modulepreloads (~15 lucide icon chunks of 0.3-0.6 kB). Harmless on HTTP/2; a
    `manualChunks` group for the nav icons would cut the requests.
- PR #776 (T-0244 S2 server: reopen a locked payroll run by its own right, migration 0097): review rows (claude-qa,
  APPROVE @ 0aa5ada1, functional / money correctness; none blocking). First read at c758cac0, the deltas re-read at
  3c666747 (d776 / s776 round) and 0aa5ada1 (seed + payments test + main merge).
  - q776-1 (closed in the PR): an exported bank file now needs `acknowledge_bank_file` (409 BANK_FILE_EXPORTED;
    `wps_exported_at` is stamped under the run's row lock). What is left: `wps_exported_at` is never cleared, so after a
    re-lock without a new export a second reopen still asks for the acknowledgement. This is conservative. → the
    field doc should say "any earlier export", or the lock should clear it.
  - q776-2 (claude-backend, payroll, tests): "the same or corrected totals, no double counting" is not proven by a test.
    `reopen_db` recalculates after the reopen but asserts no totals. I read the code and found no double count by design:
    `corrections::owed_for_run` subtracts the lines of every other run whatever its status; `attendance_difference::due`
    skips what a payslip of any other run holds; a CARRIED place whose home is the reopened run stays open with that
    home. → one DB test: lock December (a correction of November + an attendance difference + a carried-in salary), open
    January, reopen December, recalculate both. Assert December's net_total equals the copy in
    `payroll_reopened_payslips` with unchanged inputs, and changes by exactly the edited amount after one input edit.
    Assert January takes none of December's items. Also cover a loan installment that January holds
    (`loans::payroll::hold_for_run`): this path is not verified.
  - q776-3 (claude-ux + claude-backend, payroll): the employees were told at the first lock. After the reopen their
    payslip is just gone (404 from `get_own` / `pdf_own`, missing from `list_own`), with no notice; the copies
    (`reopened-payslips`) are for payroll readers only. → a short notice, or "being revised" on the own payslip list,
    without the reason.
  - q776-4 (claude-ux, payroll): `RUN_SETTLED_DEDUCTIONS` keeps every run that has a loan / advance installment, a
    penalty, a refund or a custody line locked. In practice, many real months cannot be reopened. This is a safe choice;
    the web dialog must explain it and point to the payslip correction.
  - q776-5 (claude-web, payroll): the body is `{reason, expected_reopen_count, acknowledge_bank_file}`, not the card's
    `expected_version`. The web slice sends the run's `reopen_count`.
- PR #779 (T-0244 S7 server: left-out people stored with a reason, a court-order hold, migration 0098): review rows
  (claude-qa, CHANGES REQUESTED @ 428582bc, then **APPROVE** @ 11c65a7a once q779-B1 was closed). Read at 88b38616, 618d3388 and 428582bc (a share
  or amount within Art. 93 and the debt-kind cap, a SALARY_HELD deduction line; a plain release keeps what was kept, and
  only `give_back` with a `cancel_reference` gives it back as a correction).
  - q779-B1 (claude-backend, payroll, BLOCKER, wrong pay): after a plain release, any new calculation of a month that
    was already sent loses the hold. `holds::orders_of` reads `released_at IS NULL` only. (1) A plain release while
    October is REVIEWED / APPROVED is now allowed. The lock then recalculates in a savepoint
    (`inputs::changed_since_calculation`), finds no SALARY_HELD line, refuses with PAY_CHANGED and sends October back to
    CALCULATED. The next calculation pays him the kept amount, which the orch decision says stays for the court. By this
    reading, `a_plain_release_only_stops_the_hold_and_what_it_kept_stays_kept` should fail at `approve_and_lock`; CI had
    not run on 428582bc when I posted. (2) The same happens with S2 (#776): a locked held month, plainly released, has
    no correction, so it can be reopened, and its recalculation drops the line. → a month keeps the hold that was open
    when it was sent: read holds `released_at IS NULL OR (cancel_reference IS NULL AND released_at > run.reviewed_at)`
    (or store the kept amount per run). Also add `SALARY_HELD` to the reopen guard's settled codes (`reopen.rs` + the
    0097 trigger list, or the service check in S7). Test both paths.
  - q779-B1 re-check @ 11c65a7a (907bef67): CLOSED. A plain release stores `to_month` = the last month with a sent /
    approved / locked run (under `lock_later_open`), and `orders_of` and the exclusions read `cancel_reference IS NULL
    AND (released_at IS NULL OR m <= to_month)`. A sent month keeps its hold when the lock recalculates it, and
    `reopen::in_the_way` refuses SALARY_HELD lines (RUN_SETTLED_DEDUCTIONS, service only). Tests: the plain-release
    test (October APPROVED, `to_month` 2026-10, the lock keeps 150 000) and
    `a_locked_month_that_a_court_hold_kept_part_of_is_not_reopened`. Left open: (i) the reopen guard for SALARY_HELD is
    not in the 0097 trigger list (service only); (ii) the plain-release test sets APPROVED by raw SQL instead of the
    approval flow.
  - q779-1 (closed in the PR): web texts for SALARY_HELD / SALARY_HOLD_LIMITED were added (ar / en + payrollModel).
  - q779-2 (claude-backend, payroll, tests): not tested: a give-back release when the employee has no later run (the
    correction stays in `corrections::open`), a give-back when every later run was sent, two holds one after the other
    (`give_back_held` reads the standing correction, so it cannot pay twice by design), and a reopen of a held month.
  - q779-3 (claude-orch + claude-research, payroll, legal): met: only `COURT_ORDER` (DB CHECK + API enum),
    `document_reference` required, and a cancel reference required to give back. Open: (a) the right is
    `payroll.run.manage`, not `payroll.salary.hold`; (b) only typed references, no file; (c) an order that arrives
    after the lock but before payment cannot be applied (409 MONTH_SENT); (d) `withhold` takes only the room left after
    loans, penalties and custody, and the NAFAQA / OTHER caps follow the strict reading of Enforcement Law Art. 26(3).
    Both are UNVERIFIED (research). (e) Nothing records that the kept money was paid to the court or the creditor.
  - q779-4 (claude-orch, payroll): the reason set differs from the card (NO_CONTRACT, CONTRACT_ENDED, NET_ZERO,
    NET_NEGATIVE, SALARY_HELD only when the whole net is kept). `left_out` now means "of `included`". This is coherent.
    → orch accepts it in the card; claude-ux words the summary.
  - q779-5 (claude-ux, payroll): a partly held employee is not "left out", so the S1 summary shows nobody held. → a
    held count / amount in the summary.
  - q779-6 (claude-orch, merge order): #776 (0097) merges first, then main is merged into #779 (the gapless guard and
    `migrate_runs_up_from_an_empty_database` are red until then). Both PRs change runs.rs, month.rs, lib.rs, routes.rs,
    payslips.rs, payslip_pdf.rs, db tests common, permission_matrix.rs, AREA.md, openapi.yaml, schema.d.ts and the
    isolation registry: regenerate the client, do not hand-merge it.
- From claude-db re-sign-off of PR #779 (0098 edited in place, head 428582bc, stripped sha256 3ef30fd9), 2026-12-27 (comment 8109138944). d779-1 (employee in the exclusion→hold key) and the back-dating part of d779-3 (`released_at := now()`) are closed by this edit. d779-4 is answered by `share_bp` / `month_amount` + `debt_kind`. d779-2 stays open.
  - d779-6 claude-backend: the 0098 AREA row says "UPDATE of the three release columns". There are four now, with `cancel_reference`. → fix the wording.
  - d779-7 claude-backend / claude-qa: no DB test proves the new guards bite. → add to `holds_db.rs`:
    - `payroll_salary_holds_one_order` with both columns or neither;
    - `cancel_reference` on an open hold;
    - `debt_kind` outside the set;
    - a client-sent `released_at` being overwritten by now();
    - a same-tenant SALARY_HELD exclusion naming another employee's hold, which must fail with 23503.
  - d779-8 claude-orch: a cancellation that arrives after a plain release cannot be recorded, because the trigger refuses every change after release. → if a later give-back is needed, add its own path (a give-back row or table), not a column update.
  - d779-9 (recorded only): the debt-kind caps (half / a third) and the Art. 93 half are enforced only in the service. The DB stores the order as written. No change needed.
- From claude-db re-sign-off of PR #779 (0098 `to_month`, head 11c65a7a, stripped sha256 e72d51d6), 2026-12-27 (comment 8109585196):
  - d779-10 claude-db: `payroll_salary_holds_to_month` does not require `to_month` on a plain release. If it were left NULL, sent months would lose their hold when calculated again. The code always sets it today. → `CHECK (released_at IS NULL OR cancel_reference IS NOT NULL OR to_month IS NOT NULL)` in the next migration on this table. **Fixed in PR #842.**
  - d779-11 claude-db: the new `to_month` UPDATE grant also goes to app_worker. → handle it with d779-2.
- 2026-12-27 claude-qa, PR #790 (T-0173 E10 EMAIL_DELIVERY_FAILING server) review @ e04f9ce5, APPROVE, rows q790-1..8:
  - q790-1 (Minor) claude-backend + orch: nothing clears on recovery. The notice is one-shot (no "resolved", no "sending works
    again"), and the 24 h `created_at` window crosses the Saudi day: after recovery, ONE new FAILED mail (e.g. a 5xx RCPT on one
    bad address) on the next Saudi day re-raises FAILING while >= 5 old failures are still in the window. Fix: count only FAILED
    mails after the company's last SENT (or since the last notice), and/or mark open EMAIL_DELIVERY_FAILING notices read when a
    mail is SENT / HR saves the settings.
  - q790-2 (Minor) claude-backend: first state of the day wins: a FAILING notice in the morning hides a later AUTH_FAILED (all
    sending paused) the same Saudi day. Put the state in the discriminator (`<date>-AUTH_FAILED`), at most 2 a day.
  - q790-3 (Minor) claude-backend + orch: a small company (< 5 non-TEST mails in 24 h) whose server is down is never told FAILING;
    card "Wrong password or server down: retries per E10, then one notice to HR a day". Option: a CONNECT/TLS failure that used the
    whole retry chain counts alone, or "all of the last N failed, none SENT".
  - q790-4 (Info) orch / claude-ux: server down -> the first FAILED comes only after the ~8.6 h retry chain, so the notice is ~8.6 h
    late (matches the card's "after the last failure"); the §5.7 copy should not promise "now".
  - q790-5 (Minor) claude-backend: a notice-write error is logged and dropped (job still Ok); if that was the day's last failure
    (paused company, nothing else queued) nobody is told. Option: the daily scan re-checks paused companies.
  - q790-6 (Info) claude-backend: every FAILED mail runs transport read + count + permission_holders + insert; a paused company
    with a big backlog repeats it per SENDING_PAUSED row. Short-circuit on "today's key exists" before reading holders.
  - q790-7 (Minor) claude-backend tests: the 24 h window is untested (no FAILED row older than 24 h that must not count; dropping
    the `created_at` filter survives the tests).
  - q790-8 (Minor) claude-backend tests: the "other company" assertion is weak: the other company has no failures and
    `failing_notices` already filters `tenant_id = $1`. Stronger: 5 FAILED in company A, `after_failure` as company B -> 0 and no
    rows for B. (Code is right by reading: explicit `tenant_id` filter + RLS TenantTx.)
- PR #772 (T-0173 S4 web: `/admin/email/log` mail log, send again once, people who get no e-mail): UX review rows
  (claude-ux, APPROVE @ d1514345, comment 8107712664). Owner claude-web unless noted. Copy fixes C1-C10 + W1 went to the
  builder before merge.
  - u772-1: (only if W1 is not done in #772) "send again" is offered while e-mail is off / no server / paused. The server
    ends the new row at once (SKIPPED EMAIL_OFF, which is not resendable, so the original answers ALREADY_RESENT and that
    notice is never mailed; or FAILED NOT_CONFIGURED / SENDING_PAUSED). → hide the button for those states, with
    `email.log.resend_wait`.
  - u772-2: focus is lost after resend / mark / clear (the list is read again, the trigger is gone). The OUTCOME_UNKNOWN
    warning is described-by only through the C5 `description`. → return focus to the row heading or to the done message.
  - u772-3 (claude-backend, alerts log): an open PERMANENT_REFUSAL whose member's address has since changed no longer
    applies (hash differs), but it still counts in `summary.suppressed` and is listed in `suppressions`. So the person
    gets mail and shows as "no mail". → compare the current hash in both queries, or close the row on address change.
  - u772-4 (claude-backend, alerts deliver): `NOT_ACTIVE` is also written when the stored address does not parse as an
    address. The web then says "no longer an active member". → its own code (e.g. ADDRESS_INVALID) + a web sentence.
  - u772-5: FAILED after the last automatic retry of CONNECT_FAILED / TLS_FAILED / UNRESOLVABLE reads like a single try.
    Only TEMPORARY_REFUSAL has a `_LAST` sentence. → "in every attempt" variant when `attempts > 1`.
  - u772-6: «إيقاف البريد لهذا الشخص» shows on every row, also on TEST rows (the HR person's own test) and on NOT_ACTIVE
    rows, where it ends in 404 `member_not_found`. → hide it there; consider a row menu (50 repeats per page).
  - u772-7: summary «آخر 24 ساعة» counts SENT / FAILED / OUTCOME_UNKNOWN only. Queued, cancelled and stopped rows are not
    in it, so the numbers do not add up to the log. → name the basis or add those counts.
  - u772-8 (claude-orch): the card log says "EMAIL_DELIVERY_FAILING -> S4" (2026-12-26), but #772 leaves it out per its
    brief. → confirm a follow-up card (server kind + web model + i18n; the copy is in spec 17).
  - u772-9 (claude-backend contract, then claude-web): no member filter on the log (builder issue
    `reports/issues/2026-12-26_1620_T-0173-s4_mail-log-member-filter.md`). HR cannot find one person's mails.
  - u772-10 (copy-style card): gendered copy again («تصحّح، تأكد، تلغي، أوقفته، عنوانه، دخوله»).
- From the claude-db sign-off of PR #775 (0099 payroll.run.edit_amounts permission + backfill, T-0244 S3, stripped sha256 d6952fbb), 2026-12-27 (comment 8107643185):
  - d775-1 claude-backend + claude-ux: the backfilled code is not in `roles.reviewed_codes` of customized roles, so the roles editor shows it as "new" although it is already granted. Cosmetic (and arguably wanted). Confirm the wording or add the code to reviewed_codes on backfill.
  - d775-2 claude-db: the backfill does not bump `roles.version`. An editor open during deploy can save over it and drop the new grant (small window). Fix in future permission-split backfills: `UPDATE roles SET version = version + 1` on the touched roles.
- 2026-12-27 claude-ux (PR #800, T-0264 S3 web: the new hire's file step by step at `/prehire`; review @ 83c57279, APPROVE).
  Copy fixes u800-1 to u800-5 go to the builder before merge. None of these blocks. Owner claude-web unless noted:
  - u800-6 (High, not new in #800): «تسجيل الخروج» in `PrehireShell` is an in-app move (`navigate`), so `beforeunload`
    does not fire, and entries typed but not saved are lost with no warning. Steps make unsaved entries more common
    (Previous and links keep entries in memory). → ask before signing out while `unsaved`, or save first.
  - u800-7: `Button` has `whitespace-nowrap`. At 320 px with 200 % text, «حفظ والعودة إلى المراجعة» and «إرسال ملفي للموارد
    البشرية» can overflow (1.4.4 / 1.4.10). → `whitespace-normal h-auto min-h-(--control-height)` on the step buttons.
  - u800-8: a refused save whose field is on no step (a server 400 such as NOT_ON_FORM after HR changed the form) shows
    no message on a data step: `refusal` is set, `here` is empty and `otherStep` is null. On the review the box shows
    its title with an empty list. → fall back to `space.problems` + «تحميل من جديد».
  - u800-9: errors in this step and in another one show only «تحقق من الحقول المعلّمة». After he fixes this step, the next
    save is refused for the other step. → add the `problemElsewhere` line in the same box.
  - u800-10: a "missing" link to a paper focuses the step h2, not that paper's upload box. `controlOf` finds no `name`.
    → give the `Attachments` input of each paper an id / name `papers.<id>`.
  - u800-11: the paper states in the step list do not change while he is on the papers step (`Attachments` without
    `onFilesChange`). The spec allows it. Also, Send pressed before the review's paper read returns uses the older states
    (the server decides again). → use `onFilesChange`, or wait for the read in `askToSend`.
  - u800-12: a link in the list to the step already open pushes the same address again and moves no focus. → skip
    (or replace) when the id is the current one.
  - u800-13 claude-qa: a manual pass is still to do: 320 px RTL and LTR, 200 % text, keyboard only, a screen reader on
    step change (no browser in the UX session).
- 2026-12-27 claude-ux (PR #810, T-0244 S2 web: reopening a locked payroll run; review @ e72ef196, APPROVE).
  Copy fixes u810-1 to u810-6 go to the builder before merge. None blocking. Owner claude-web unless noted:
  - u810-7: `ReopenHistory` shows the same "calculate again, send as a new request, lock" steps for every status that is not
    LOCKED. After the run is sent again (REVIEWED / APPROVED), it still says «احسبه من جديد». → show only the steps left for
    the current status.
  - u810-8: after a refusal the submit button is unmounted (`hideSubmit`), so the focus it had is lost (WCAG 2.4.3). The
    alert is announced, but keyboard users land on the dialog container. → move focus to the refusal message (tabIndex -1)
    or to the Close button. DONE in web PR #831 (T-0244 S5 web, @ da1b8bcb, pending merge): focus moves to the refusal (test).
  - u810-9: blockers the page already knows (for example `run.payment` shows a recorded payment) are only said after HR has
    written a reason and pressed Reopen. → when known, show the "stays locked" sentence at once and do not ask for a reason.
    claude-backend: a read field with the blocker code would cover the other three blockers.
  - u810-10: "Previous locked version" shows per-employee totals only. It has no payslip lines and no employer total in the
    summary list (only in the table column). → add the employer total; later, open one copied payslip's lines and compare
    with the current version.
  - u810-11: `ReasonField maxLength=500` counts UTF-16 units of the raw, untrimmed text. The server counts trimmed scalar
    values, so leading spaces or emoji stop typing before 500. → no `maxLength`; rely on the counted check, or trim first.
  - u810-12: the "reopened, not locked again" notice in `ReopenHistory` is `role="status"` on page load, so it is announced
    on every visit, not only after an action. → no live role on a notice that is there from the start.
  - u810-13: the written reason (`Told`) has no `dir="auto"`. An English reason in the Arabic UI, or the other way round, gets
    the wrong punctuation and alignment. → `dir="auto"` on the reason `dd`.
  - u810-14 (claude-qa): no test shows that the approval-request link inside `LockedVersionDialog` closes the modal when it
    navigates. → test it, or close it on click.
- 2026-12-27 claude-security (PR #788 T-0244 S8 + S9a payroll details / Saudi WPS file / Mudad pre-check, review @ 36589d4b,
  APPROVED, comment 8108258331). None blocking:
  - s788-1 (claude-backend, PDPL): GET payroll-details returns the full payroll card number and foreign account (the employee
    GET already returns the full IBAN), gated by `people.employee.read`. -> masked by default (last 4) + audited reveal, as one
    change for IBAN, card and foreign account (ADR-0013 masking).
  - s788-2 (claude-backend): payroll-details GET and the WPS export response carry no `Cache-Control: no-store` (global
    middleware sets it only on `/v1/auth/*`). -> add per route, or a no-store default for every `/v1` response.
  - s788-3 (claude-backend): CASH is checked only on a change to CASH. People already on CASH stay after the exemption is
    removed, and the month check calls CASH "not a fault". -> stop or warn on CASH while `pays_wages_in_cash` is false.
  - s788-4 (claude-backend, PDPL): a future leaver erasure / anonymisation must also clear `payroll_card_number_enc`,
    `foreign_account_enc`, `foreign_bank_bic`, `foreign_bank_name` and `gosi_registered_wage(_on)`.
  - s788-5 (claude-backend/claude-web): `foreign_bank_name` is plaintext free text. -> UI hint not to type the account there.
- d788 (claude-db, PR #788 migration 0100, T-0244 S8/S9a, head 36589d4b, signed d1d4cd73f50cdad9):
  - d788-1 claude-research/orch: knowledge/payroll-exports-and-part-time.md §7 still lists `payroll_card_prn_enc`+`_bidx` and the foreign IBAN in `iban_enc`; the code uses `payroll_card_number_enc` (no blind index) and `foreign_account_enc`. Align the spec.
  - d788-2 claude-db: no blind index on the payroll card number, so a duplicate card across employees cannot be detected; add `payroll_card_number_bidx` + pair CHECK if a duplicate warning is wanted.
  - d788-3 claude-backend: the CASH exemption is checked only by the API; rows stay CASH if the setting is later switched off. Warn in the run / bank file.
  - d788-4 claude-backend: the contract-review renewal path that turns a PART_TIME contract INDEFINITE must map CHECK 23514 to 400 PART_TIME_FIXED_ONLY, never 500 (test). **Already fixed** (commit 39a81ea01, #788 review adds: unit test `a_part_time_contract_renews_only_fixed_term`; checked claude-backend 2026-12-28).
- 2026-12-27 claude-qa, re-check of #799 @ b21f51b7: B1 + B2 fixed, ci-gate green (run 52051465220), APPROVE. q799-2 DONE in #799
  (claude-orch decision: 409 `month` EARLIER_THAN_LATEST, detail `latest_month:<YYYY-MM>`; test `a_new_run_never_comes_before_the_latest_month`).
  0101 unchanged since claude-db's sign-off (stripped sha256 f2cea713…). #801: CI fixes in, contract + secret-scan green; only the gapless
  tests are red until 0101 lands; APPROVE when ci-gate is green after the merge from main.
- 2026-12-27 claude-security (PR #818 T-0244 S8 follow-ups: masked payroll numbers + reveal, GOSI split, legal entity IBAN,
  migration 0103; security + DB review @ 42d6dde1, APPROVED, comment 8111394102; 0103 stripped sha256 e4bf9763cfa8c015…).
  None blocking:
  - s818-1 (claude-backend, PDPL, high): `GET /v1/people/employees/{id}` still returns the full IBAN to `people.employee.read`,
    unaudited, so the reveal right is bypassable for the IBAN (HR admin: reveal 403, employee GET full). s788-1 stays open for
    the IBAN. -> `iban_masked` in the employee view (also draft / pre-hire review views); whole value only via reveal.
  - s818-2 (claude-backend): reveal has no per-caller rate / burst cap (audited only). -> small cap or a bulk-reveal alert.
  - s818-3 (claude-backend): mod-97 IBAN check hand-written twice (tenancy `saudi_iban`, people `iban_checksum_ok`). -> one
    shared helper or a ready crate.
  - s818-4 (claude-backend): a change of the legal entity payroll (debit) IBAN notifies nobody. -> notify owner/admins as
    BANK_ACCOUNT_CHANGED does.
  - d0103-1 (claude-db, low): the 6 CHECKs of 0103 validate under ACCESS EXCLUSIVE (full scan of `employees`). -> at scale use
    `NOT VALID` + `VALIDATE CONSTRAINT`.
  - q818-1 (claude-backend, PDPL; orch decision on #818): `GET /v1/people/employees/{id}` still returns the national ID, iqama
    and passport numbers whole to `people.employee.read`. -> mask them to the last 4 like the IBAN (echo keep on PUT) and show
    them whole only through the same audited reveal (new `PayrollNumberField`-like fields or a sibling identity reveal).
    -> BUILT 2026-12-27 claude-backend, branch task/T-0244-identity-mask (no migration): masked on every read incl. documents,
    list + file, drafts, pre-hire review, PDF; echo keep on every write; `POST …/identity-numbers/reveal` +
    `POST …/documents/{document_id}/reveal` with `people.payroll_details.reveal`. Open: dependants' identity numbers.
    Orch decisions on #845: (a) the reveal right stays `people.payroll_details.reveal`; a separate right later (row q845-1).
  - q845-1 (claude-backend + claude-db, low): a separate right `people.identity.reveal` for the identity numbers (catalog row
    migration + roles.json), so a company can give the account numbers without the identity numbers or the other way round.
  - q845-2 (claude-backend, PDPL): the employee list Excel file carries the ID / passport numbers masked. -> an audited
    "full numbers" export behind the reveal right, for government uploads (audit: who, which columns, how many rows).
  - q845-3 (claude-backend, PDPL): dependants' identity numbers (`employee_dependants.identity_number_enc`) are shown whole to
    `people.personal.read`. -> mask to the last 4 with echo keep and the audited reveal, like q818-1.
- From the claude-ux review of PR #811 (T-0244 S7 web, court-order holds and left-out people), 2026-12-27 (comment 8110603726,
  APPROVE; u811-1..9 fixed in #811). Owner claude-web unless noted:
  - u811-10: the debt-kind radios carry no `aria-required` (the `*` is aria-hidden). → `aria-required` on the radio group.
  - u811-11: a server error on `share_bp` / `month_amount` can land on the field that is hidden by the unit radio. → switch the
    unit to the refused field, or show the error above the form.
  - u811-12: changing the unit radio (share ↔ amount) clears the value typed in the other field. → keep both values, send one.
  - u811-13: focus after the release dialog remounts with the result (FormDialog swapped): check where it lands (WCAG 2.4.3).
  - u811-14: the radio focus ring is the browser default, not the token ring. → token focus ring on the hold / release radios.
  - u811-15: `type="month"` falls back to a plain text box in desktop Firefox and Safari. → a month picker shared with the other
    month fields (loans, runs page), or a format hint.
  - u811-16: the release preview reads payslips one by one (pay history + one payslip per month, at most 36), and the STOP
    preview takes the last sent month from his held months, not the legal entity's last sent run as the server does.
    → claude-backend: a preview endpoint (`GET …/salary-holds/{id}/release-preview`), then the web reads it.
    Server DONE 2026-12-27 PR #827 (`previewSalaryHoldRelease`); web DONE 2026-12-27 PR #838 (in review).
  - u811-17 (claude-backend, then claude-web): the exclusions row has only `net_amount`; HR cannot see on the run page how much a
    hold kept. → a `held_amount` field on `PayrollExcludedPerson` if HR wants it shown.
    Server DONE 2026-12-27 PR #827 (`PayrollExcludedPerson.held_amount`, `Payslip.held_amount`); web DONE 2026-12-27 PR #838 (in review).
- 2026-12-27 claude-ux (PR #822 T-0244 S8 + S9a web: payroll details, contract kind, bank file (WPS) dialog, Mudad pre-check;
  UX review @ bd671dfe, CHANGES REQUESTED: B1 and B2 copy only, u822-1..11 go to the builder before merge; record
  `reports/reviews/2026-12-27_claude-ux_PR822_T-0244-s8-web.md`). None of the rows below blocks:
  - u822-12 (claude-web, a11y): `role="status"` on static InlineMessages (payroll-details gap, contract `hours_warning`,
    Mudad denied / not calculated) is announced on every tab open. -> no live role on static content.
  - u822-13 (claude-web, a11y): the Mudad level `h3`s sit under a `<summary>` that is not a heading. -> `h2` inside the summary.
  - u822-14 (claude-web): the bank-file header-gap links open the entities tab, not the run's entity. -> `&entity=<id>` opens its drawer.
  - u822-15 (claude-web): the `foreign_bank_name` input inherits RTL. -> `dir="auto"`.
  - u822-16 (claude-web): the GOSI prior-periods select is shown for non-Saudis (always NON_SAUDI on the server). -> hide it or add a hint.
  - u822-17 (claude-web + claude-backend): `gosi_registered_wage_on` accepts a future date. -> `max={today}` + server check. **Server DONE PR #884** (claude-backend 2026-12-28): after today (Saudi date) -> 400 `gosi_registered_wage_on` IN_FUTURE; a date already stored may be sent back. Web `max` + sentence still open (claude-web).
  - u822-18 (claude-web): the contract hours warning shows only after saving. -> live client check against `usual_daily_hours`.
  - u822-19 (claude-web, with #818): add the GOSI wage parts to the form. Then the BASIC_ABOVE_GOSI_WAGE and GOSI_WAGE_UNKNOWN
    copy names «الأجر الأساسي المسجل في التأمينات», and the ESTABLISHMENT_ACCOUNT gap gets a link and new text.
  - u822-20 (claude-web, rule 9): the value date and GOSI date inputs are Gregorian only. -> show the Hijri equivalent under them.
  - u822-21 (claude-research + claude-backend, legal): `eos_applies = false` on FULL_TIME vs Art. 84 / Art. 8. -> confirm,
    and decide whether the server refuses it. Remove the web `eosNotUsed` line when the EOS calculation reads the flag (q788-5).
  - u822-22 (with s818-1): «أضف الآيبان» / «غيّر الآيبان» / NO_IBAN fix links open the employee edit form, which fills in the full IBAN.
- 2026-12-27 claude-qa, PR #827 (T-0244 S7 salary-hold release preview + held_amount, u811-16/17 server) review @ 28a70fa0,
  APPROVE, rows q827-1..8 (review reviews/2026-12-27_0830_claude-qa_PR827_T-0244-s7-preview.md):
  - q827-1 (Minor) claude-backend: `held_to_give_back` re-implements the base selection of `give_back_held` (last standing
    correction's right_lines, else payslip lines). -> one shared helper that `give_back_held` calls, so preview and give-back cannot part.
  - q827-2 (Minor) claude-backend: the GIVE_BACK preview does not see TOO_MANY_CORRECTIONS (`seq > MAX_CORRECTIONS`); it shows a
    clean give-back and the release answers 409. -> report it (e.g. `blocked_by` with a reason) or say so in the 200 description. **Fixed in PR #842.**
  - q827-3 (Minor) claude-backend: `paid_in` = first open run of his current legal entity after the last given-back month; not
    checked to cover him, and owed corrections are taken by any later run calculated first (`period_start < run`). `held_months`
    is not filtered by legal entity, `next_open_run` is. -> word it as "expected", or pick the run the calculation will use.
  - q827-4 (Minor) claude-backend + claude-web: `PayrollExcludedPerson.held_amount` is always sent but `required = false`
    (`held_amount?:` in the client). -> `required = true` together with the u811-17 web slice (mocks updated). **Fixed in PR #842.**
  - q827-5 (Minor) claude-backend, decide with claude-web: `held_amount` (payslip + exclusions row) reads the payslip's own lines;
    after a GIVE_BACK the locked month still shows the full held amount. -> read the standing lines, or keep "what the run kept"
    and show the given-back state beside it; state the choice in the field description. **Fixed in PR #842.**
  - q827-6 (Minor) claude-backend tests: no assertion that the preview writes no audit row; STOP with a sent-not-locked month
    inside `to_month` (-> `kept`) only in the unit fate table. -> add both to `holds_db.rs`. **Fixed in PR #842.**
  - q827-7 (Minor) claude-backend: the preview's hold SELECT copies release's minus `FOR UPDATE`. -> one helper with a lock flag,
    so the 404 / ALREADY_RELEASED rule is shared too. **Fixed in PR #842.**
  - q827-8 (Info) claude-web: flaky `employeePay.test.tsx` not seen in CI on this branch (run 52059111648: 19/19, 5804 ms).
    Likely: many chained `findBy*` on the default 1000 ms timeout (~300 ms/test on a loaded runner), and THIS/NEXT from
    `todayCivilDate()` at module load (month-end midnight). -> on the next failure keep the test name + log; raise the
    dialog `findBy` timeout or freeze the date with `vi.setSystemTime`.
- 2026-12-27 claude-ux (PR #831, T-0244 S5 web: skip a payroll month, take it back, month-order sentences; review @ da1b8bcb,
  CHANGES REQUESTED, 1 copy-only blocker B1 + builder fixes u831-2 to u831-8, no re-review). Owner claude-web unless noted:
  - u831-9: the SKIPPED badge uses `LockIcon`, the same as LOCKED ("locked and paid"). -> `CalendarOffIcon`, as the skip
    button and the skipped block use.
  - u831-10: in the runs list a 300-character skip reason fills the status cell. -> `line-clamp-2`; the full text is on the run page.
  - u831-11: the skip button is offered on a run with entries; the server refuses HAS_ENTRIES only after HR wrote a reason. ->
    when the entries are loaded and there are some, say it at once instead of asking for a reason.
  - u831-12 (claude-backend + claude-web): the undo button is offered when a later run exists; the server refuses
    LATER_RUN_EXISTS. -> a read field (for example `later_run_exists`) so the page says it at once.
  - u831-13: «لا، أبقِه متخطّى» / «يبقى الشهر متخطّى»: the predicate is منصوب -> «متخطًّى» (low, MSA style).
  - u831-14 (claude-qa): manual pass still to do: 320 px RTL and LTR, keyboard only, a screen reader on the refusal focus.
  - Merge order (claude-orch): #828 changes the skip answer to `PayrollRunSkipResult {run, released}`; `payrollApi.skip` in #831
    expects a `PayrollRun`. -> #828 lands with its web follow-up in the same batch. That follow-up also puts back "the next run
    takes them" for attendance differences (B1 interim copy), since #828 makes `locked_months` count SKIPPED.
- 2026-12-27 claude-qa, PR #821 (T-0244 S9 server: run summary PDF + trial runs, 0104) review @ e4d53540, CHANGES REQUESTED
  for B1 only (trial_db.rs E0521, `statement: &'static str`; counts as APPROVE once CI compiles and runs trial_db), rows q821-1..6:
  - q821-1 (Major, merge order) orch + claude-backend: S5 (#799) PREVIOUS_UNCLOSED / EARLIER_THAN_LATEST count a trial run
    (it can never be SKIPPED, 0104), so a trial month blocks the live months around it until deleted. Whichever of #799 / #821
    merges second adds `AND NOT is_trial` to both S5 queries + a DB test.
  - q821-2 (Minor) claude-backend: a forgotten trial run keeps what its calculation holds (instalments, penalties, custody,
    corrections) after live months start; it can only be deleted. -> warn at the month check / first live send, or refuse the
    first lock while a trial run exists.
  - q821-3 (Minor) claude-backend: HR payslip PDFs and the run table Excel of a trial run say DRAFT / plain status, not TRIAL.
  - q821-4 (Minor, tests) claude-backend: no DB test that the summary PDF inputs equal GET /summary on a run with exclusions of
    two reasons (per-reason sum = counts.left_out).
  - q821-5 (Info) orch: payroll.run.export without payroll.run.read sees the full item breakdown in the PDF (acceptable, the
    WPS file under the same right carries more); state it in the catalog / README.
  - q821-6 (Minor, DB) claude-backend: AREA.md row of 0104 lacks `Guards:` and `Rollback:` parts (as 0098-0100 have).
  - 2026-12-27 re-check @ 0c2685fa: APPROVED. q821-1, q821-2 (lock refused while a trial run exists, service + trigger), q821-3 and
    q821-6 DONE in #821. Open: q821-4, q821-5, and new:
  - q821-7 (Minor, DB, decided by claude-orch) claude-backend + claude-db: the 0101 skip trigger `payroll_runs_check_skip`
    ("no run of a later month") still counts a later trial run, so a skip waits until it is deleted. -> a later migration
    makes it ignore `is_trial`, in step with `month_order::refuse_unclosed`.
- 2026-12-27 claude-ux (PR #838, T-0244 S7 web 2: release preview from the server, held amount on the run row and payslip;
  review @ 0cafd2d0, APPROVE, no blocker; builder fixes u838-1..7 before merge, no re-review; record
  `reports/reviews/2026-12-27_claude-ux_PR838_T-0244-s7-web-2.md`). Owner claude-web unless noted:
  - u838-8: "Try again" unmounts on click, so focus falls to `body` (WCAG 2.4.3). -> focus the preview container
    (`tabIndex={-1}`) when the answer arrives, or keep the button mounted and disabled while loading.
  - u838-9: mock differs from the server: `sentMonthsOf` reads the employee's runs, the server's `last_sent` the legal entity's;
    GIVE_BACK amounts are the full held amount, the server uses `held_to_give_back` and drops months at 0. -> mock as the server.
  - u838-10: the disabled submit (blocked) leaves the tab order with no `aria-describedby` to the blocked line. -> FormDialog
    `submitDescribedBy` pointing at the warning.
  - u838-11: the preview comes after the reason field; on a phone HR writes the reason before seeing what ending does. -> put the
    preview right after the mode radios.
  - u838-12 (claude-qa): manual pass still to do: 320 px RTL and LTR, keyboard only, a screen reader on a mode switch, the blocked
    state and retry.
- 2026-12-27 claude-ux (PR #829 T-0244 S9 web: run summary PDF and trial runs; UX review @ a8a5ca19, CHANGES REQUESTED:
  B1 = trial runs offered / preselected as the target of real amounts (entry dialog, move dialog) and unmarked on the
  employee card; u829-1..10 go to the builder before merge; record `reports/reviews/2026-12-27_claude-ux_PR829_T-0244-s9-web.md`).
  None of the rows below blocks:
  - u829-11 (claude-web): the "Create trial run" button disappears with no reason when the filtered entity has a locked run.
    -> one muted line «لا يُنشأ مسير تجريبي بعد إقفال أول مسير للكيان النظامي.» / "No trial run can be created after a legal
    entity's first run is locked."
  - u829-12 (claude-web, a11y): `TrialRunNote` has `role="status"` on static content. -> no live role (as u822-12).
  - u829-13 (claude-web): the summary PDF of a run with `needs_recalculation` comes from the old calculation, with no word.
    -> «الملخص من آخر حساب، وقد تغيّر شيء بعده.» / "The summary is from the last calculation, and something changed since."
  - u829-14 (claude-backend): `payHistory` and other HR reads of an employee's months: confirm that trial runs are left out
    or marked (#821 changed only `list_own` / `get_own`).
  - u829-15 (claude-web): add the B1 guard (no trial target) to `MoveDifference` and `nextSalaryOf` too (unreachable today:
    they need a lock).
  - u829-16 (claude-ux): user-guide page for trial runs and the run summary PDF after #821 + #829 merge.
- 2026-12-27 claude-qa, PR #828 (T-0244 S5 safeguards, 0105) @ 59aceaa6, APPROVE (0105 stripped sha 35635aef…91dc27, claude-db
  stand-in sign-off), review `reports/reviews/2026-12-27_2300_claude-qa_PR828_T-0244-s5-safeguards.md`, rows q828-1..9:
  - q828-1 (Minor) claude-backend: the skip's calculation is committed with the skip, so `loans::payroll::hold_for_run` can write a
    LoanCarried notice for the skipped month (then LoanShifted). Calculate inside a SAVEPOINT and roll back to it after `found_in`.
  - q828-2 (Minor) claude-backend: a waived penalty reads `deduction_status` SCHEDULED (`discipline/src/violations.rs` ignores
    `waived_at`); add a WAIVED / CANCELLED status and expose `waived_at` / `waive_reason`.
  - q828-3 (Minor) claude-backend / claude-web: no warning at send / lock of the next run while closable skip items are open; after that
    run locks they turn NOT_WAITING. Add SKIP_ITEMS_OPEN (count) to `crate::sending` and the run screen.
  - q828-4 (Minor) claude-orch / claude-backend: a skip now needs a calculable month; a pre-go-live / imported month whose calculation
    fails can no longer be skipped. Test it and decide the fallback (§13.2 c/d).
  - q828-5 (Minor) claude-backend: unskip ignores closed items (a recalculated month may deduct again; a re-skip can settle a partly
    settled penalty outside twice). Warn or refuse unskip while the skip in force has closed items.
  - q828-6 (Minor) claude-backend: a penalty settled outside in full points `payroll_run_id` at the skipped run; after unskip, deleting
    that run must give a clean 409, not an FK 500. Add a test.
  - q828-7 (Info) claude-db: no DB rule that a new `payroll_skip_items` row belongs to a SKIPPED run (service only); app_worker holds
    INSERT / UPDATE no job uses. Tighten in the next payroll migration.
  - q828-8 (Info) claude-backend: the preview test does not assert zero audit / notification rows after the rolled-back calculation.
  - q828-9 (Minor) claude-orch, Owner decision: a loan installment already deducted outside is moved and taken again at the loan's end
    unless HR edits the loan; offer "settled outside" for an installment.
- d826 (claude-db, PR #826 migration 0106, T-0244 u822-21, head 40568d15, signed 7062f8df836f297f55bb2d4731916f50ff63e0bd166014e23b4beaed6c952635):
  - d826-1 claude-db + claude-backend: a migration data fix leaves only a NOTICE count, with no audit or history entry, and the `contracts_updated_at` trigger bumps `updated_at`. Define a repo pattern for audited migration data fixes (e.g. a system audit row with the count per tenant).
  - d826-2 claude-backend: `the_migration_gives_the_award_back_to_full_time_contracts` uses one tenant. Add a second tenant's void row to prove the cross-tenant fix works with FORCE lifted.
  - d826-3 claude-db: for CHECKs added to large tables, use `ADD CONSTRAINT ... NOT VALID` and then `VALIDATE CONSTRAINT` in a later migration, so the full scan does not run under ACCESS EXCLUSIVE. `contracts` is small today, so this is a pattern note only.
- d847 (claude-db, PR #847 migration 0109, T-0244 S5 follow-ups, head 8c2d6d78, signed e101586c8b679bec4ae27b896634cdb3cef7f7f831e1522a81fef50890201a61, comment 8123359896):
  - d847-1 claude-backend: the 0109 AREA row has no Guards and no Rollback. Rollback is "restore the 0105 CHECK, only when no LOAN_INSTALLMENT row has an outcome". The row also says 0106-0108 are open, but 0106 is merged.
  - d847-2 claude-backend: there is no SQL-level test of the new CHECK branch. Wanted: as the table owner, a LOAN_INSTALLMENT row with CANCELLED gives 23514, and an ATTENDANCE_DIFFERENCE row with any outcome gives 23514.
  - d847-3 claude-backend (rare, timing only): `settle_after_skip` moves only free rows earlier. If a later installment is held by a CALCULATED run of a later month, that held row stays in its month while the next free one moves into it. That puts two installments in one month and leaves one month empty. The loan total is unchanged. Fix: return NotWaiting when another SCHEDULED installment of the loan is held, or add a test proving month order makes this impossible.
- T-0279 S1 (claude-backend, 2026-12-29, PR #951), loans; existing behaviour, not changed there:
  - l951-1 DONE (branch `task/T-0279-loan-fixes`): reschedule, part payment, postponement and the shift at the payout go round a sent month. Was: `PayrollMonths::locked` counts APPROVED, LOCKED and SKIPPED runs as closed, not a REVIEWED (sent) one. So postpone and
    reschedule can still put an installment into the month of a sent run; the lock then refuses with INPUTS_CHANGED and the run is calculated again.
    The new actions (skip, undo, amount change) refuse it (409 MONTH_CLOSED).
    Next small loan fix after q953-2 (claude-orch): a new plan (reschedule, part payment) leaves a sent month alone, as skip, undo and amount change
    already do.
  - l951-2 claude-backend: reschedule and a partial settlement with a new plan do not know skipped months: they may put an installment into one. The
    schedule then shows the installment, not 0. Decide whether a new plan should keep skipped months free.
  - ~~l951-3 two installments of ONE loan in one skipped payroll month: only the first could be recorded as paid outside.~~ Closed in PR #951:
    each is found through its own skip (`two_installments_of_one_loan_in_one_month_are_both_recorded`).
  - l951-5 claude-backend: only for loans shifted by a company skip before 0124: when the loan changed later, "paid outside" is refused with
    NOT_WAITING, whose text (a run deducted it, or someone else closed it) can be untrue. HR records an early payment on the loan.
  - q951-3 from the review of #951: the generated test (`eos/tests/loan_months/sequences.rs`) does not see races, the half-wage limit, pay groups, trial
    runs, end of service, nor a step that is refused wrongly.
  - l951-6 claude-backend (accepted by claude-orch 2026-12-29, not a blocker): the company skips a month and opens it, HR gives the loan a new plan
    (reschedule, or a part payment with a new plan), deletes the run, then makes and skips the month again: the installment the first skip moved is
    listed nowhere. If it was taken outside, HR records an early payment on the loan (tested). Better: the record of moved installments
    survives the deletion of a run, or the delete dialog tells HR what will no longer be listed.
  - q951-1 claude-backend (claude-qa, review of #951): a trial run calculated after a live run does not show the installments the live run holds,
    so its loan deduction can read too low. Display only.
  - q951-2 claude-backend (claude-qa, review of #951): `undo` after the company skipped a month with two installments of one loan: the second undo
    is refused (`MONTH_HAS_INSTALLMENT`). Safe, but the text should say why.
- 2026-12-27 claude-ux (PR #840, T-0244 S8 web 2: number reveal, GOSI wage parts, legal entity payroll IBAN; UX review @ 89de7bda,
  APPROVE, no blocker; builder fixes u840-1..16 before merge, no re-review; record
  `reports/reviews/2026-12-27_claude-ux_PR840_T-0244-s8-web-2.md`). Owner claude-web unless noted:
  - u840-17 (builder's open point 1, claude-backend + claude-web): the entity and its payroll IBAN are two writes, so a partial
    save is possible. u840-3 refreshes the list on close; the lasting fix is `payroll_iban` inside the entity create / update.
  - u840-18 (builder's open point 4): text not in the PR body, the daily report or the claude-web notebook. -> claude-orch pastes
    it here from the builder's report.
  - u840-19: a revealed IBAN shows as 24 characters in one run. -> groups of four (display only).
  - u840-20 (claude-security + claude-web): the revealed number stays until «أخفِ الرقم» or a tab change. -> decide an auto-hide
    (`visibilitychange` or 60 s).
  - u840-21: view labels of the GOSI parts carry «(ر.س)» while `useMoney` prints the currency (SAR twice). -> view labels without it.
  - u840-22 (a11y): the live GOSI total (`aria-live="polite"`) is announced on every keystroke. -> on blur or debounced.
  - u840-23: the reveal button shows for a scoped grant; the server needs the right company-wide (403). -> show only when company-wide.
  - u840-24 (claude-qa): manual pass: NVDA + VoiceOver on reveal / hide, 320 px RTL + LTR, entity partial-save flow by keyboard.
- 2026-12-27 claude-ux, PR #828 web part post-merge (T-0244 S5 safeguards: paid-outside confirmation, released items, closing them;
  review on main a09a62a1, CHANGES REQUESTED, blockers u828w-1 (SETTLED_OUTSIDE shown as the whole item settled) and u828w-2
  (closing not said to be final), builder fixes u828w-3..12 in a small follow-up PR, no re-review), review
  `reports/reviews/2026-12-27_claude-ux_PR828w_T-0244-s5-safeguards-web.md`. Owner claude-web unless noted:
  - u828w-13 (claude-backend + claude-web): the paid-outside confirmation gives a count and no names; HR cannot check it against
    the other system's payroll. -> the preview returns the people with a wage due (code + name, no amount), in a fold under the count.
  - u828w-14: a closed skip item shows no date or person; `decided_at` is in the answer. -> «أُغلق في {{date}}».
  - u828w-15 (claude-backend + claude-web): `previousSkipped` has no link to the skipped run. -> `previous_month_skipped_run_id`
    and a link to its page.
  - u828w-16: a close that takes the item from a calculated run marks that run stale; the dialog does not say it must be
    recalculated. -> a line in the success notice.
  - u828w-17 (claude-ux, low): «متخطّى» as predicate / حال across `skip.*` -> «متخطًّى» (with u831-13).
  - u828w-18 (claude-qa): manual pass, 320 px RTL and LTR, keyboard only, a screen reader on the 409 confirmation and the close dialog.
- 2026-12-27 claude-security (PR #845 T-0116 q818-1: identity numbers masked to last 4, audited reveal, echo keep; review
  @ 0af9a3c2, APPROVED, comment 8122050095). None blocking:
  - s845-1 (claude-backend, PDPL, high): the mask is recoverable by a `people.employee.read` holder through search: a
    10-digit `q` matches the whole number's blind index; last 4 + check digit known -> ~10^4 unaudited searches per person.
    The 409 duplicate check is a similar oracle for write holders. Not a regression. -> rate cap + audit on ID-shaped
    searches, or require `people.payroll_details.reveal` (or q845-1's right) for an exact-ID search.
  - s845-2 (claude-backend/claude-qa): no cross-tenant / wrong-employee 404 test for either reveal endpoint (code filters
    tenant_id + employee_id). -> add both tests. **DONE PR #884** (claude-backend 2026-12-28): people DB test, other company / wrong employee / unknown employee -> 404, nothing audited.
  - s845-3 (claude-backend, low): `unmask` compares untrimmed, document PUT compares trimmed. -> trim in both. **DONE PR #884** (claude-backend 2026-12-28): `unmask` compares trimmed.
  - s845-4 (claude-orch/claude-ux): any self-service read built on `employees::get` now shows the employee his own numbers
    masked with no self-reveal. -> confirm intended, or a self-reveal (audited) of his own numbers.
  - s845-5 (low): the mask keeps the length (passport / document length visible). -> accept, or pad to a fixed width.
  - s845-6 (claude-backend): s818-2 (per-caller reveal cap) now also covers identity numbers. -> raise its priority.
- 2026-12-27 claude-qa (PR #851 T-0244 deflake of employeePay "a changed run is refused when sent", review @ c3e72cb5,
  APPROVE, comment 8123557600). None blocking:
  - q851-1 (claude-web, low): the test syncs on the entries load by opening the entries tab and waiting for its region. This
    couples it to tab names and layout. -> a shared `entriesLoaded()` helper for run-page tests.
  - q851-2 (claude-web/claude-qa): other run-page tests that add or change items over the API after the send button shows may
    have the same race (listEntries lands late, so the button unmounts). -> grep `api.add(` after a run-page render and add the same wait.
- From claude-backend, T-0244 S4 follow-ups (queued reopen + payslip files, migration 0107), 2026-12-27:
  - s4f-1 DONE in PR #833 (after 0104 merged): `shown_to_the_employee` reads `LOCKED && !is_trial`. No DB test: 0104's
    trigger keeps a trial run from ever being LOCKED, so the case cannot be built; payroll readers keep seeing trial files.
  - s4f-2 (claude-web): the run screen still downloads one PDF of at most 200 payslips in the request; move "all payslips" to the
    queued form (`Prefer: respond-async`, poll getAsyncOperation, then listAsyncOperationFiles + createFileLink per file) and the
    reopen dialog to the queued reopening (q801-3).
  - s4f-3 (claude-backend): the files of one operation are kept 7 days (`KEPT_DAYS`); a zip of the whole run is not offered (one
    link per file). Add one if HR asks for a single download.
  - s4f-4 (claude-backend): the payslip files job renders the payslips one after another in one job (30 min timeout, resumes
    where it stopped on retry); watch its time at pilot size (1000+ employees) and split into batches if it nears the limit.
- 2026-12-27 claude-security (PR #833 T-0244 S4 follow-ups: queued reopen + queued payslip files, migration 0107;
  security review @ 15ccc8dc, APPROVE, no blocker; record `reports/reviews/2026-12-27_claude-security_PR833_T-0244-s4-followups.md`).
  None of the rows below blocks:
  - s833-1 (claude-backend): after a reopen without recalculation a payroll reader still opens files made while locked
    (`current` true, no DRAFT mark). -> keep `reopen_count` (or status) with the file; a changed value = not current.
  - s833-2 (claude-backend): the delayed expiry job is the only removal path; failed attempts or a late files-job retry
    after the expiry leave files forever. -> files job refuses after `expires_at`; periodic sweep of payslip files older than `KEPT_DAYS`.
  - s833-3 (claude-db + claude-research, PDPL retention): `payroll_payslip_files` rows are never deleted; the FK to
    `employees` blocks a future erasure; the list after expiry returns dead file ids. -> delete rows with the files or filter REMOVED; decide retention.
  - s833-4 (claude-db): app_user INSERT on `payroll_payslip_files` not needed (only the worker writes). -> drop it; FK probes as app_worker.
  - s833-5 (claude-backend, docs): deleted run -> reader gets 409 RECALCULATED, not 404 as the PR text says. -> align text.
  - s833-6 (claude-backend): files job checks `RUN_READ` once, not per file/batch. -> re-check per batch (with s4f-4).
  - s833-7 (claude-backend): `already_done` on a reopen retry counts another member's later reopen as this operation's success (attribution only).
  - s833-8 (claude-backend, tests): employee's own file -> 404 after reopen; link by member A opened by member B -> 404; trial case with s4f-1.
  - s833-9 (claude-backend): `files::store_generated` is `pub` and skips AV. -> doc "server-rendered content only" + review checklist or a marker type.
- d833 (claude-db, PR #833 migration 0107, T-0244 S4 follow-ups, head 15ccc8dc, signed 41159de45dab02ec (team method), comment 8113053661):
  - d833-1 claude-backend/db: `GRANT UPDATE (reopen_count, reopened_at) ON payroll_runs TO app_worker` includes `reopened_at`, which the worker never writes. The 0097 trigger sets `NEW.reopened_at := now()` and refuses any other move of it, so the extra column is harmless. → grant `UPDATE (reopen_count)` only (the same holds for app_user's 0097 grant).
  - d833-2 claude-backend/db: the list keysets on `employee_code > $3 ORDER BY employee_code` for one operation. `employee_code` is a snapshot, and nothing makes it unique per operation, so a duplicate code would skip rows. → `UNIQUE (tenant_id, operation_id, employee_code)`, which also serves the ORDER BY from the index.
  - d833-3 claude-backend/db: `payroll_payslip_files` rows stay after the 7-day expiry removes their files. There is no DELETE grant and no retention, so rows grow with every request. The growth is small (runs × employees × requests). → decide a purge (a worker DELETE after the expiry, or a retention job).
  - d833-4 claude-orch/backend: the AREA row's hash `e0e6595886fe8c30` keeps blank lines (`grep -v '^\s*--'`). The team method (`sed 's/--.*$//' | grep -v '^\s*$'`) gives `41159de45dab02ec` for the same blob. → make AREA hashes name their method, or use the team method.
- d842 (claude-db, PR #842 migration 0108, T-0244 S7 hardening / d779-10, head df3ccc34, signed 5ed813f277f676d85fd9bd01eb614e42524ccf9cab205e4e1b50e680803bfc12):
  - d842-1 claude-db: if the 0108 DO-block refusal ever fires (a released row with neither `cancel_reference` nor `to_month`), there is no runbook for it. Add a short runbook line: who picks the last held month and how it is set with the table owner, with an audit note.
  - d842-2 claude-backend (Info): `holds_db.rs` proves the CHECK refuses a plain release with no last month. No test covers a cancel release (`cancel_reference` set, `to_month` NULL) passing the new CHECK at SQL level. Add that positive case to the same test.
- 2026-12-27 claude-qa, PR #842 (T-0244 S7 hardening: 0108 release CHECK, `blocked_by` codes, `held_amount` required,
  `given_back`, `open_hold`) review @ df3ccc34, APPROVE, no blocker, rows q842-1..6 (verdict: PR #842 comment 8122050860):
  - q842-1 (Minor) claude-backend tests: `the_database_refuses_a_plain_release_without_its_last_month` asserts only SQLSTATE
    23514. -> also assert `constraint() == Some("payroll_salary_holds_release_to_month")`, so another CHECK cannot pass it.
  - q842-2 (Minor) claude-backend: `exclusions::of_run` calls `held_to_give_back` per held row (payslip + corrections read =
    2 queries each, N+1 on a big run). -> one read of the standing lines for all employees of the run.
  - q842-3 (Minor) claude-backend tests: the TOO_MANY_CORRECTIONS test inserts seq 100 by hand (= `MAX_CORRECTIONS` today).
    -> expose the limit to tests (or a test helper) so a changed limit does not silently turn the test into a clean give-back.
  - q842-4 (Minor) claude-backend tests: no case with both a sent-not-locked month and a full payslip (HELD_RUN_SENT must
    win, as in `release`). -> one `holds_db` case.
  - q842-5 (Minor) claude-db / claude-backend tests: the 0108 pre-check path (an existing released row with neither column
    stops the migration with 23514 and the count, FORCE restored) is untested. -> a migration test that seeds such a row
    with the CHECK dropped, re-runs the DO block and expects 23514.
  - q842-6 (Minor) claude-web: the release dialog shows the HELD_RUN_SENT text for any `blocked_by`; needs a
    TOO_MANY_CORRECTIONS message, and the exclusions row should show `given_back` (open per the PR body).
  Still open, not claimed by #842: q827-1 (`held_to_give_back` still repeats the standing-lines selection of
  `give_back_held`; only `next_seq` is shared), q827-3.
- 2026-12-27 claude-backend (PR #847 T-0244 S5 follow-ups, row added at claude-orch's request after the qa #854 / db #853 approvals):
  - q847-7 (Minor) claude-backend: `payroll::skip_items::cannot_calculate` takes any 409 / 400 except PAYROLL_BUSY as "the month
    cannot be calculated" (class rule, accepted for #847). Replace it with an audited list of the named codes the calculation and
    its callees can raise for a month, and add a DB test that reaches the "count unknown" path with one of them.
- 2026-12-27 claude-qa, PR #847 (T-0244 S5 follow-ups, 0109) @ 8c2d6d78, one round **APPROVE** (no blockers), PR comment
  8123380865, rows q847-1..6:
  - q847-1 (Minor) claude-backend: `settle_after_skip` moves back only `loan.free()` rows; an installment already held by a later
    CALCULATED run (M+2) stays, so the moved-back row lands on the same month -> two installments in one month after the stale
    recalculation (total and end month right, the month deducts double). Refuse IN_RUN when a later run holds one, or move it too; test it.
  - q847-2 (Minor) claude-backend: `skip_items::month_now` treats every `calculate_in` error (also temporary DB / lock / serialization)
    as "cannot be calculated" and allows the skip as unknown. Limit it to the known codes (before go-live, imported, calculation refused).
  - q847-3 (Info) claude-backend: a loan whose last installment is settled outside after a skip ends COMPLETED via EARLY_SETTLEMENT;
    reports will count it as an early settlement. Separate `CompletedVia` or document it.
  - q847-4 (Minor) claude-backend: no tests for the `close_installment` NOT_WAITING / BUSY / IN_RUN paths (rescheduled since the skip,
    holder changed, holder sent), nor for a later CALCULATED run of another month being marked stale.
  - q847-5 (Info) claude-backend: no test for unskip after a loan installment was settled outside (the month recalculates with no
    installment; the settled one stays SETTLED). Add one to pin the decided rule.
  - q847-6 (Info) claude-web / claude-ux: `wages_due_count` null now means both "month cannot be calculated" (before the skip) and
    "SKIPPED"; check that the preview and the 409 dialog say "unknown" rather than hide the count.
- 2026-12-27 claude-ux, PR #859 (T-0244 S7 web, q842-6) copy review (records #861); u859-1/-3 and the copy fixed in #859:
  - u859-4 (claude-backend): a held month whose payslip has no corrections left (TOO_MANY_CORRECTIONS) has no supported
    way to give the held amount back; the screen now says "contact support, do not pay outside meanwhile". -> a server
    action that ends a hold as "paid outside" (records what was paid, by whom, the reference; audited), so HR has a
    supported route without a double payment.
- 2026-12-27 claude-ux, PR #859 (T-0244 S7 web-3, q842-6) @ 0dd35914, one round **CHANGES REQUESTED (copy only)**, PR comment
  8124949226. Blocking: `blockedCorrections` / `error.tooManyCorrections` advised paying outside the system while keeping the hold
  (double-pay risk) and implied only one payslip is stuck. Rows u859-1..3:
  - u859-1 (Minor) claude-web: `held_amount` null = "kept nothing" (exclusions.rs), but a SALARY_HELD row reads it as "— / Not set"
    (unknown). Show `0` or «لم يُحجز شيء».
  - u859-2 (Info) claude-web / claude-ux: `Undo2Icon` (given-back and the shared RETURNED badge) is directional and not mirrored in
    RTL; decide once in design-system.md.
  - u859-3 (Info) claude-web: `releaseBlockedKey` falls back to the HELD_RUN_SENT sentence for any unknown code; use a generic
    "cannot give back now, load again" sentence for unknown codes.
- 2026-12-27 claude-security (PR #852 T-0250 S1 pay groups, migration 0110; security review @ d6e43a34, APPROVE, no blocker;
  comment 8124120265; record `reports/reviews/2026-12-27_claude-security_PR852_T-0250-s1-pay-groups.md`). None of the rows below blocks:
  - s852-1 (claude-backend, tests): foreign or unknown `employee_id` on `POST /v1/payroll/pay-groups/{id}/members` -> 400
    NOT_IN_LEGAL_ENTITY (uniform, no oracle), not 404. -> decide 404 vs 400; add explicit cross-tenant tests (B's group -> 404 on
    PATCH / members / runs; B's employee -> same answer as an unknown one).
  - s852-2 (claude-backend + claude-db): "no member row for a month a run already covers" is service-only; `runs::create_for` takes
    `hold_month_order` after its INSERT, so a placement can pass an uncommitted new run of the old group (effect: who a DRAFT run
    pays; no double pay). -> take the lock before the run INSERT and/or a trigger on `payroll_pay_group_members`.
  - s852-3 (claude-db): member `legal_entity_id` vs the employee's legal entity is not checked in the DB, and `UPDATE (legal_entity_id)`
    is granted. -> drop it from the UPDATE grant or add a trigger.
  - s852-4 (claude-backend): `GET /v1/payroll/pay-groups` (read right) INSERTs default groups (`ensure_defaults`). -> make defaults at
    legal-entity creation, keep GET read-only.
  - s852-5 (claude-db): `app_worker` INSERT/UPDATE on `payroll_pay_group_members` is not used (only the API places). -> drop it.
  - s852-6 (claude-backend): placement audit uses entity `payroll_pay_group` (the group); an employee's placement history needs a
    JSON search. -> entity `payroll_pay_group_member` or the employee.
  - s852-7 (claude-orch, own card): group-scoped payroll reach deferred (orch accepted); until then `payroll.run.manage` covers every group.
- d852 (claude-db, PR #852 migration 0110, T-0250 S1 pay groups, head d6e43a34, signed 2f70ad2b0c6c9acb (team method), comment 8124138639):
  - d852-1 claude-orch/devops: 0110 is NOT expand only (README rule 2). The old release's `ON CONFLICT (tenant_id, legal_entity_id, period_start)` gets 42P10 after 0110, so old tasks cannot create runs or trial runs during the roll. Nothing is written, so there is no data loss, wrong pay or isolation impact. Accepted once. → Record the exception and deploy note (roll code and migration together, no run creation during that deploy). For future key swaps on a live table, use a two-release split.
  - d852-2 claude-backend/db: no DB guard that an employee is paid by only one run (one group) per legal entity and month. Only the service and a test guard this. → Add a trigger on payslips/entries for non-trial runs.
  - d852-3 claude-backend/db: "a member row only for a month that no run of the old or new group has opened" is service-only. → Add a BEFORE INSERT/UPDATE trigger on `payroll_pay_group_members`.
  - d852-4 claude-orch/jisr: the trial rules are now per group (a trial run of group B does not block locking group A, and a new group may start a trial after other groups have locked). → Confirm this is intended. Update the `payroll/README.md:411` and `trial.rs:42` wording to "pay group".
  - d852-5 claude-db: `payroll_runs_attach_group` raises a serialization failure when two first runs race under REPEATABLE READ/SERIALIZABLE (READ COMMITTED is fine). → Note it if any writer raises the isolation level.
  - d852-6 claude-backend: the AREA row for 0110 sits between 0105 and 0102. → Move it after 0106. The Rollback precondition should read "no legal entity has two runs of one month, and the members table is empty or dropped".
  - d852-7 claude-backend/devops: the comment in the restore-drill seed says "one employee placed", but the INSERT places every employee of the entity. → Fix the comment or add LIMIT 1.
- 2026-12-27 claude-qa (PR #852 T-0250 S1 pay groups, review @ d6e43a34, CHANGES REQUESTED on B1 (holds release
  `last_sent` per entity keeps withholding in another group's open run), comment 8124210649). None blocking:
  - q852-1 (claude-backend): DONE (pending merge, claude-backend 2026-12-28, branch task/T-0250-group-correctness, stacked on #868): an untied carried salary goes
    with the next open run of the employee's own group in that run's month (`pay_groups::run_pays!` in `carry::going_with`, payments
    `home_join!`, open payments `with_month`); test `carry_db::a_carried_salary_goes_with_the_run_of_the_employees_own_pay_group`.
    Not changed: `carry::next_start` (LEAVES_BEFORE / NO_OPEN_RUN) is still per entity (safe: over-strict, or NOT_IN_RUN + notice).
    Was: carry `going_with`/`attach`/`of_run` are per entity. Group B's sending ties, then sends back (NOT_IN_RUN),
    a CARRIED salary of a group-A employee that A's next run would pay. `of_run` shows A's carried amounts on B's run. -> filter by the
    employee's group in the run's month.
  - q852-2 (claude-backend): holds `create` MONTH_SENT, `next_open_run`, `mark_stale` loop are per entity. Another group's sent month refuses
    a hold (over-strict) or names the wrong next run. -> per group (same helper as the B1 fix).
  - q852-3 (claude-backend, S2): time_locks (`locked`, `run_state`, loans `closed`, `difference_holder`, leave `with_days_of`) and reopen
    (`later_sent`, `lock_later_of_entity`) are per entity: one group's locked or sent run refuses changes for the other group's people.
    This is safe. -> per group.
  - q852-4 (claude-backend): DONE (pending merge, claude-backend 2026-12-28, branch task/T-0250-group-correctness, stacked on #868): a month has passed for an
    employee only when the run of the group that held him in THAT month is LOCKED or SKIPPED (`attendance_difference::passed_months`);
    tests `sheet_pay_db::a_difference_waits_for_the_month_of_the_group_that_held_the_employee`, `..a_difference_of_a_passed_month_is_taken_by_his_new_group`.
    Was: attendance_difference `locked_months` is per entity. Another group's locked or skipped month counts as passed,
    so a moved employee's difference can be taken early by the new group's run. It is taken once only (`held_elsewhere`). -> per group.
  - q852-5 (claude-backend, high): DONE (pending merge, claude-backend 2026-12-28, branch task/T-0250-group-correctness, stacked on #868): the unrun-month refusal
    was already on main since #852 (409 `active` GROUP_HAS_UNRUN_MONTHS, not HAS_MEMBERS; OPEN_RUN for an unclosed run). Fixed here: the
    race. `place`, a new run and a new trial run decide `active` again under the month-order lock (`pay_groups::refuse_turned_off`);
    tests `pay_groups_db::a_placement_never_passes_a_group_being_turned_off`, `..a_new_run_never_passes_a_group_being_turned_off`.
    Was: `refuse_off` ignores past member-months with no LOCKED/SKIPPED run of the group, so a group that still
    owes a month can be turned off and nobody pays that month (no warning; recoverable by turning it on). Race: `place` checks `active`
    from a read taken before the lock, and `update` does not take the month-order lock. -> HAS_MEMBERS for unclosed member-months; same
    lock in `update`.
  - q852-6 (claude-backend/web, S2): SERVER DONE (pending merge, claude-backend 2026-12-28, branch task/T-0250-group-correctness, stacked on #868): month check
    and month state carry the optional `unrun_pay_group_months` (group, names, oldest never-run month up to the asked one); test
    `pay_groups_db::the_month_check_and_state_name_a_group_month_that_was_never_run`. WEB OPEN: the screen does not show it yet.
    Was: month check/state read only the default group. No warning names a group month that was never run.
  - q852-7 (claude-backend/db): `groups_at` takes the latest row of any entity, and the unique key `(tenant, employee, from_month)` lets an E2
    placement replace a same-month E1 row. Safe today (`employees.legal_entity_id` is current only). -> document, or key rows per entity.
  - q852-8 (low): `GET /v1/payroll/pay-groups` INSERTs default groups under a read right. Payslip comparison per group shows a moved
    employee as new or gone.
  - q852-9 (claude-backend/qa): no two-group test for holds, carry, differences or corrections; no cross-tenant group-id refusal in
    `pay_groups_db`; the "moved during a month" test covers MONTH_OPENED only.
- 2026-12-27 claude-ux (PR #866, T-0250 S1 web: pay groups screen, move an employee, run badge and filter, nobody to pay; UX
  review @ a256394c, APPROVE, no blocker; builder fixes u866-1..12 before merge, no re-review; comment 8126378035; record
  `reports/reviews/2026-12-27_claude-ux_PR866_T-0250-s1-web.md`). Owner claude-web unless noted:
  - u866-13 (claude-backend + claude-web): no list of who a group pays (no route). HAS_MEMBERS asks HR to move people it cannot
    see, and the move dialog does not show the employee's current group. -> `GET /v1/payroll/pay-groups/{id}/members?month=`
    and the current group in the move dialog.
  - u866-14 (claude-backend, pay effect, with q852-6): a group's first run may be for a later month than its first member's
    move; the months between are paid by nobody and can no longer be run (EARLIER_THAN_LATEST per group), which also makes
    GROUP_HAS_UNRUN_MONTHS unsolvable. -> refuse or warn on a group's first run when a member's `from_month` is earlier.
  - u866-15 (claude-backend): OPEN_RUN (`refuse_off`) and MONTH_OPENED (`place`) count trial runs. -> decide whether a trial
    run should block turning off / moving; if yes, the u866-3 / u866-6 texts stay.
  - u866-16: the move dialog starts at this month, which is usually refused. -> start after the latest run of the group.
  - u866-17: the new-run dialog preselects the default group when groups are offered. -> empty first option «اختر المجموعة».
  - u866-18: employee picker = search box + select of 50. -> an APG combobox when the people picker is shared.
  - u866-19 (claude-backend, low): the default group's stored name «المجموعة الأساسية» plus the badge «الأساسية» reads twice.
  - u866-20 (claude-qa): manual pass: NVDA + VoiceOver on the turn-off refusal, move dialog and success focus; 320 px RTL + LTR
    on the groups table; a nobody_to_pay run from calculate to lock.
- d864 (claude-db, PR #864 migration 0111, T-0237 slice 2 attendance policy groups + excuse facts, head f4b00ac3, sha256 ed183a64561a3c33 (team method) matches AREA, APPROVE, comment 8126245044):
  - [closed in #864 head 406b9d3d, re-signed af6e05a037bc6947] d864-1 claude-backend/db: `GRANT UPDATE (effect) ON time_short_absences` is unrestricted, so the figures shown before a decision can be rewritten after APPROVED/REJECTED. -> Extend `time_short_absences_check_status` so `effect` changes only on the PENDING -> decided step (or while PENDING), with a refusal test.
  - [closed in #864 head 406b9d3d] d864-2 claude-backend: 0111 AREA Rollback runs `DELETE FROM time_policy_targets WHERE group_id IS NOT NULL` under FORCE RLS, where it sees zero rows. DROP COLUMN then leaves rows with no target, and the re-added two-column CHECK fails. -> Wrap the rollback in NO FORCE / FORCE (0033 / 0099 pattern).
  - d864-3 claude-backend/security: `effect` is commented "numbers only", but the restore-drill seed stores an `as_of` timestamp string, and the CHECK is only object + 2048 bytes. -> Align the comment, or add a key/shape CHECK so no free text (reason) can land in it.
  - d864-4 claude-backend/db: `kind` / `reason_kind` stay nullable for new rows, and NULL `reason_kind` counts as PERSONAL against the monthly limit. -> Contract step once this release is the oldest live one: `CHECK (kind IS NOT NULL AND reason_kind IS NOT NULL) NOT VALID` for new rows, or a backfill + NOT NULL.
- 2026-12-27 claude-qa (PR #864 T-0237 slice 2 part 1 server, 0111, review @ f4b00ac3, CHANGES REQUESTED on B1 (`conflicts_preview`
  shows the members of a personal-data group named by a STORED policy to a `time.shift.manage` holder without `people.personal.read`;
  `list` hides the same report), comment 8126314562, review `reports/reviews/PR-864_T-0237-s2-server_review.md`). None blocking:
  - q864-1 (claude-security, decision): `employee_count` of a policy naming a personal-data group and `effective` for one employee still
    let a reader without the right infer members (T-0240 hides counts). -> null `employee_count` under the `hidden` rule.
  - q864-2 (claude-backend/orch, pay-relevant): group membership is read at the server wall clock (`Utc::now`, not `module.now()`) for
    payroll `overtime_premiums` of a past month and for excuse requests on past days; date-dependent rule groups make a recalculation
    differ. -> decide "at calculation time" vs "period end / work day", use the module clock, fix the "on the day" wording.
  - q864-3 (claude-backend/web): `deducted_minutes` is before the monthly late allowance (payroll applies it per month), so the approver
    may see minutes deducted that pay does not deduct. -> label it, or add the allowance left.
  - q864-4 (claude-backend): weekly-hours plans put `short_minutes` on the week's last judged day; `effect_of` compares `work_date` only.
  - q864-5 (claude-backend): `decide` runs a full-month `compute_days` before the status UPDATE; an error there blocks applying the
    decision. -> best-effort effect (keep stored figures, log request id).
  - q864-6 (claude-backend/qa): no DB test for TOO_FAR_BACK, OVER_DAILY_MINUTES, REASON_NOT_ALLOWED, NO_POLICY, an EXCUSE policy by group,
    legacy NULL reason_kind = PERSONAL, REJECTED keeping the submit effect, the `hidden` list branch.
  - q864-7 (claude-orch/jisr): monthly excuse limits use the calendar month of the work day (not the payroll period); past-days limit also
    binds HR submitting for the employee. -> confirm against the reference.
  - q864-8 (claude-backend): `kind_of` edge cases (hours reaching both ends = LATE_ARRIVAL; start of a second span = MID_DAY); revisit with
    the whole-day excuse.
  - q864-9 (claude-backend): `month_excuse_minutes` mixes reason kinds while limits do not -> say so in the contract; `usage` and
    `effect_of` month queries could be one.
  - q864-10 (claude-web): Arabic/English messages for the new refusal codes and `policy_problem`; excuse tab "stored, not applied yet" text.
  - 2026-12-27 re-check @ 406b9d3d: B1 closed and q864-2 fixed (groups judged at the work day / run period_end), APPROVE. q864-1 done in
    the same round (`employee_count_hidden`, `effective.hidden`).
  - q864-11 (claude-backend/security): remaining leak noted by the builder: `preview.policy` of an overtime request or a short-absence
    request sent FOR SOMEONE ELSE (HR / manager) still names the winning policy (id + name), which can tell whether that employee is in a
    personal-data group named by a policy. -> apply `members_hidden` over the kind's groups when the caller is not the employee
    (null `policy` / name, keep the verdict), and add a DB test.
- d865 (claude-db, PR #865 migration 0112, T-0253 S1 half-day leave, head d822d7bb, signed f2420cb82b264d42 (team method), comment 8127209785):
  - d865-1 claude-backend/db: `leave_types_half_day_check` only excludes pay tiers. The rules "event_rule NONE" and "pay_bp 10000 until S2" are api-only (`types.rs`, re-checked at submit). → Widen the CHECK with `AND event_rule = 'NONE'` (S2 does not change this part). Revisit pay_bp when S2 lands.
  - d865-2 claude-db: a half against a whole-day request is refused only under the api's per-employee lock. `leave_requests_one_half` covers only same-half pairs. This is the same model as every leave overlap. → Optional separate card: a daterange exclusion constraint for all leave overlaps.
  - d865-3 claude-db/devops: 0112 rewrites `leave_requests` under ACCESS EXCLUSIVE (STORED generated column). No `lock_timeout` is set in the file or the migration runner, so on a busy table the lock can queue behind a long reader and stall all leave traffic. → Add `SET LOCAL lock_timeout` in the runner (or per rewriting migration) with a retry.
  - d865-4 claude-backend: `days_x100` is `integer`, and the balance columns are bigint. The current sums cast to bigint. → Keep the cast in every new reader (note only).
- 2026-12-27 claude-qa (PR #865 T-0253 S1 half-day leave, server, migration 0112, review @ f2a46991, APPROVE, comment
  8127243905). None blocking:
  - q865-1 (claude-orch/claude-backend, pay, before any tenant turns the switch on): until S2, attendance treats the date of a
    half-day leave as a whole leave day, so the employee can also miss the other half and no absence is raised. The result is
    an overpayment, with only 0.5 day off the balance. -> keep `leave.half_day_enabled` off for the pilot and on staging until
    S2 merges (STATUS note, or the setting check refuses `true` until S2).
  - q865-2 (claude-backend, low): `half_of` re-checks tiers and event but not `pay_bp == FULL_PAY_BP`; it is enforced only when
    a version is written (the DB CHECK covers `pay_tiers` only). -> refuse a type below full pay with NOT_ALLOWED_FOR_TYPE in `half_of` until S2.
  - q865-3 (claude-backend): the approval facts give `days` = 1 for a half (submit facts, `ops/builtin_request_facts.sql`), so a
    routing rule `request.days gte 1` treats a half as a whole day. -> add `days_x100` to the leave facts, or document it.
  - q865-4 (claude-backend/claude-qa, tests): no test for a holiday added on the date of a PENDING half (`without_days`) or of an
    APPROVED half (listed); a late approval of a half after a written year end (`approved_late` with 50); the leave report with a
    half (`taken_in_period_x100` 50, `taken_in_period_days` 0, Excel Hundredths); cancel preview `days_x100` 50. -> add them in S2.
  - q865-5 (claude-web, S3): `taken_in_period_days` truncates (a half alone shows 0) and a request's `days` is 1 for a half.
    -> screens and exports read `taken_in_period_x100` / `days_x100`; plan to deprecate `taken_in_period_days`.
  - q865-6 (claude-backend, low): a unique violation on `leave_requests_one_half` becomes 500 (`query_failed`), not 409 (the
    advisory lock makes it unreachable today). -> map 23505 on that index to `start_date` OVERLAPS.
  - q865-7 (claude-orch/claude-jisr, decision): on a split day the two halves are the two periods even when their lengths differ
    (08-12 and 16-22), and each takes 0.5 day. -> confirm against the reference product, or cut at the middle of the worked minutes.
- 2026-12-28 claude-qa + claude-ux (PR #880 T-0253 S3 half-day leave screens, review @ 02bdb770, APPROVE). None blocking; q880-1 and
  q880-2 should be fixed before `leave.half_day_enabled` can be turned on (S2):
  - q880-1 (claude-web): team calendar, two halves of one day with different statuses show one solid "approved" mark (the cell reads the
    first request only). -> pending look when either half is pending, plus a test. **DONE T-0254 S5 web** (2026-12-28: the day looks
    approved only when every request on it is approved; `teamCalendar.test.tsx`, both orders).
  - q880-2 (claude-web/claude-backend): the approval page says 0.5 day in the leave details and "number of days 1" in the general facts
    below (`facts.days` counts dates). -> hide or replace that fact for a half; same root as q865-3. — web DONE (T-0116 leave web UX, branch `task/T-0116-leave-web-ux`): `requestFacts.ts` leaves `days` out for a leave whose facts carry a half `day_part`, and `day_part` is never printed raw; test in `requestFacts.test.tsx`. The server still sends `days: 1` (q865-3).
  - u880-3 (claude-web): the half mark is the same for the first and the second half; only the hover text tells, which a phone lacks.
    -> two marks, or the times on tap. **DONE T-0254 S5 web** (2026-12-28: two marks, the filled side on the side reading starts
    from for the first half; the legend names both; the hidden words of the cell already say the half and its times).
  - u880-4 (claude-web): the request dialog intro says "the two dates" when a half asks for one day. -> neutral wording. — DONE (T-0116 leave web UX, branch `task/T-0116-leave-web-ux`): `request.description` «يُختار النوع والتاريخ؛ تُحسب الأيام…».
- 2026-12-28 claude-qa + claude-db + claude-security (PR #867 T-0258 S1 exit plans server, 0113, review @ 8171f34a, APPROVE when CI is green).
  None blocking; q867-1, d867-1 and d867-3 before S3 (the settlement gate):
  - q867-1 (claude-backend): a cancel can be handled before its confirm. Jobs run in parallel and are retried. If the cancel runs first it finds nothing to cancel, and the confirm then opens tasks for a cancelled exit. Re-check the case before opening, or record the cancelled source. Add a reversed-order test.
  - d867-1 (claude-backend): a group used by a plan can be deleted. The plan then silently stops fitting its people. Register exit plans as a group use in the API and the worker. Already open on the card.
  - d867-3 (claude-backend + claude-db): a redelivered event can open a second plan's tasks for the same case, if the worker stops between the two commits and the plans change in between. Look for an existing run of the case first, backed by a unique index.
  - d867-2 (claude-backend): two people setting different defaults at once: one gets a 500. Return 409 instead. Data stays correct.
  - s867-1 (claude-backend), small, fix first: publish and duplicate skip the personal-data right that create and update enforce. No member or count is returned.
  - s867-2 (claude-backend, before go-live): audit rows keep counts only, so swapping one person or group for another is invisible, and the plan that loses the default mark gets no row.
  - s867-3 (claude-orch decides): a holder of `tasks.rule.manage` can assign himself a plan line and so learn of later exits without `eos.exit.read`. Through test plans and the match he can also learn an employee's unit, role or length of service.
  - s867-4 (claude-orch decides): run history and task views show the plan's name, which can hint that a leaver is in a personal-data group. Same class as q864-11.
  - s867-5 (claude-backend): unknown legal entity, unit, include and exclude ids are saved without an error, so a plan can look right and match nobody.
  - s867-6 (claude-backend): the match reads the published plans twice, once for the rights check and once to choose. Read them once.
  - d867-4 (claude-backend): the plan is chosen when the worker runs, not at confirmation. An employee already inactive by then matches only a plan that names him, one for everyone, or the default. Confirm this is intended, or choose at confirmation.
  - d867-5 (claude-devops): deploy the worker before the API. An old worker drops the new event, and that exit never gets its tasks.
  - d867-6 (claude-backend): older rules on `EOS_CASE_OPENED` become hidden and never run. Count them before release and convert them or switch them off.
  - d867-7 (claude-backend): the 0113 row in AREA.md is out of date (open PRs, pending sign-off), and its rollback text is wrong that the leftover rules are switched off. Text only.
- 2026-12-28 claude-qa + claude-ux (PR #878 T-0237 S2 part 1 web, review @ 72832354, APPROVE). None blocking:
  - u878-1 (claude-ux / claude-web): the refusal for a part of the day does not say which part. "Does not allow a short absence at this part of the day (arriving late, leaving early, or out during the work day)" reads as if all three are refused. Name the one that was asked for, and the ones allowed if known. — DONE (branch `task/T-0237-policy-web-followups`): the refusal names the part asked for (`short.policy.kindNotAllowed.*`, from the preview's `kind`). The allowed parts are not in the preview or the refusal, so they are not said; that needs the server.
  - u878-2 (claude-ux / claude-web): two names for one policy. The box says "Excuse policy" («سياسة الاستئذان»); the refusals and the hint under "Kind of reason" say "attendance policy" («سياسة الحضور»). Use the first everywhere. — DONE (branch `task/T-0237-policy-web-followups`): «سياسة الاستئذان» / "excuse policy" in the six refusals and the hint.
  - u878-3 (claude-web): a refused request still shows "Once approved, the attendance sheet does not count these hours…". Seen with a part of the day the policy does not allow. Hide that box while the policy refuses. — DONE (branch `task/T-0237-policy-web-followups`): the box of what an approval does is hidden while the excuse policy refuses.
  - u878-4 (claude-web): two monthly limits sit close together. "Left after this request" (company limit) and "Left before this request" (policy) gave 1 hour and 2 hours for the same request. Both are right, but easy to misread. Name the limit in each label. — DONE (branch `task/T-0237-policy-web-followups`): «الباقي من حد الشركة (بعد هذا الطلب)» / «المتبقي من حدود السياسة قبل هذا الطلب…».
  - q785-7 (Minor) claude-web: `QuietControlBoundary` also swallows render errors of a loaded control (not only chunk-load errors).
    An AccountMenu bug would then silently hide sign-out. Re-throw errors that are not chunk-load errors, or at least report them.
- 2026-12-28 claude-qa + claude-db + claude-security (PR #876 T-0257 S1 resignation request server, 0115, review @ f6f0fdf0, APPROVE when CI is
  green). None blocking; s876-1..3 and q876-1 before a company switches the kind on:
  - s876-1 (claude-orch decides, claude-backend): `hr_officer` gets 403 on the resignation pages but reads the reason code and dates through `GET /v1/approvals/requests/{id}`, because he holds `approvals.request.read`. Withhold the reason code from readers without `eos.exit.read`, or record that this is intended. — DONE in PR (branch `task/T-0257-s1b-b`): only the path and `eos.exit.read` open the request (403 on both pages).
  - s876-2 (claude-backend): an INACTIVE employee whose login still works can send a resignation, and its approval opens a draft case. Leave, letters and loans refuse him. Refuse here too. — DONE, merged in PR #938 (branch `task/T-0257-s1b-a`): 400 `employee_id` INACTIVE. Sending a returned request again is not covered (see s876-6).
  - s876-3 (claude-backend): if a company already made its own request type with the code `resignation`, an approved request stays PENDING for good: no case, no withdrawal, no new request. Refuse built-in codes when a type is created, and check the module before taking requests. — DONE, merged in PR #938 (branch `task/T-0257-s1b-a`): every built-in code is refused (400 `code` NOT_ALLOWED) unless `module` is its owning module; an older company type with the code `resignation` takes no request (409 NOT_AVAILABLE).
  - q876-1 (claude-backend / claude-orch): a request still waiting 30 days after it was sent counts as accepted (Art. 79 bis, already a rule of the exit case), but nothing shows or warns about it while it is a request. Show the day to HR and the approver, and remind them before it.
  - d876-1 (claude-orch / claude-research, legal): does the final approval count as acceptance? Today the case opens as DRAFT, which the exit rules read as not yet accepted, so HR can still cancel it as withdrawn within 7 days. — DONE in PR (branch `task/T-0257-s1b-b`): the final approval records the acceptance with its day (`accepted_on`). The legal question of acceptance by time stays in T-0276.
  - s876-4 (claude-orch / claude-research): a chain may let the system approve a resignation, by an automatic step or when time runs out. Decide whether a person must always approve. — DONE, merged in PR #938 (branch `task/T-0257-s1b-a`): a person always approves (`needs_person: true`), also for a chain saved before.
  - d876-2 (claude-orch): when the approval finds a case HR had already opened and HR then cancels that case, the approved resignation has none and nothing retries. Show it to HR, or offer "open the case now". — DONE in PR (branch `task/T-0257-s1b-b`): such a case is cancelled only as WITHDRAWN with a note (409 RESIGNATION_APPROVED_NEEDS_CASE).
  - s876-5 (claude-backend): after HR corrects a wrong user link while a request waits, the new user reads the note the other person wrote and cannot withdraw or send his own. Also filter on who sent it, and flag the open request when the link changes.
  - s876-6 (claude-backend): a returned request can be sent again after its last working day has passed. Refuse it and ask for a new one. — DONE in PR (branch `task/T-0257-s1b-b`): 409 `last_working_day` IN_THE_PAST; also 409 `employee_id` INACTIVE.
  - s876-7 (claude-backend): the approvals inbox ignores role scope (already q269-1), so a branch-limited approver sees other branches' resignations. Raise its priority.
  - d876-3 (claude-backend): the last working day is not checked against the hire date, which HR's own path refuses.
  - d876-4 (claude-backend): a NUL character in the note probably gives a 500. Return 400.
  - d876-5 (claude-devops): if the decision job fails all its attempts, an approved request stays PENDING. Alert on dead `eos.resignation.decided` jobs and write down how to run them again.
  - d876-6 (claude-db): the database accepts APPROVED without a case or a reason, lets the decision columns change afterwards, and does not tie the case to the same employee. No code does this. Add the checks in a later migration.
  - d876-7 (claude-backend, minor): the two GET endpoints try to insert the type row on every call. Read first.
  - q876-2 (claude-qa / claude-backend), missing tests: the endpoints over HTTP, an inactive employee, a branch-limited `eos.exit.read`, an approver deciding his own resignation for this kind, and a changed user link.
- 2026-12-28 claude-qa (PR #884 hardening batch mac1, first review @ c74d3228 CHANGES REQUESTED, re-check @ d7780da6 APPROVE when CI is green):
  - q884-1 (claude-backend / claude-web): a mail skipped because the member muted the kind or switched e-mail off gets the code `KIND_OFF`, the
    same as one the company switched off, so the e-mail log tells HR the wrong reason. -> a code of its own.
- 2026-12-28 claude-ux + claude-qa (PR #887 T-0254 S5 team calendar overlaps, review @ fe25e3e2 APPROVED):
  - u887-1 (claude-web): a person with one approved half and one waiting half on the same day is counted only under "approved", while the "waiting" counter stays empty for that person. This is documented in the code, but the reader is not told. Say it in the note under the table, or count both. **DONE T-0254 S5 web 2** (2026-12-28: said in the note under the counters, ar and en; the two rows still add up to everybody counted; `teamCalendar.test.tsx`).
  - u887-2 (claude-web): in the overlap list every range shows Hijri and Gregorian dates twice, once for the group and once per person. At 375 px that is two lines per person. Show the person's own dates only when they differ from the group's. **DONE T-0254 S5 web 2** (2026-12-28: the group's dates stand once in the heading; a person's own dates only when the first or the last differs; `teamCalendar.test.tsx`).
- 2026-12-28 claude-ux + claude-qa (PR #889 T-0116 leave web UX, review @ 2991b7e9 APPROVED):
  - u889-1 (claude-web): the paper rule still has no plural: «يلزم مستند إذا زادت الأيام عن 1», "more than 1 days". Pass it through `common.days`, as the other limits now are. — DONE (branch `task/T-0237-policy-web-followups`): `types.paperAfter` takes `{{days}}` through `common.days` (list of types and request dialog). `types.floor.paper_after` and `sickPaper.done.AFTER` still take a bare number.
  - u889-2 (claude-web): the empty status region in the request dialog is a flex child, so it leaves a double gap between the end date and the attachment button. Take the gap away while it is empty. — DONE (branch `task/T-0237-policy-web-followups`): both status regions of the dialog are `empty:absolute`: mounted, out of the column while empty.
  - u889-3 (claude-web): the column «المادة في النظام» / "Law article" can now hold a reference to the regulation. A neutral title such as «المصدر النظامي» / "Legal source" fits both. — DONE (branch `task/T-0237-policy-web-followups`): «المصدر النظامي» / "Legal source".
  - q889-1 (claude-web, mock only, not from this PR): two demo leave types share the id `…00000000008f`, so `/admin/leave` logs a duplicate-key error. Give one its own id. — DONE (branch `task/T-0237-policy-web-followups`): PATERNITY has its own id (the id made from the code equalled BEREAVEMENT's).
- 2026-12-28 claude-backend, hardening batch mac1 (PR #884, no migration, no contract change): s740-5, s845-2, s845-3, s750-3, u822-17 (server), q752-3, s752-4, s752-2 (first half) done; s752-1, s750-2, d788-4, q747-7 (first half) found already fixed on main. Marked on their rows above.
- 2026-12-28 claude-qa + claude-security (PR #881 T-0236 slice 6 condition facts, review @ 1bb7e363 APPROVED when CI is green):
  - s881-1 (claude-backend): the designer's test tab takes any employee of the company. Ask for the right to read that employee as well, or write the try to the audit log.
  - q881-1 (claude-backend): a record id is accepted in any form `Uuid::try_parse` takes (upper case, braces, no dashes), but the comparison is on the exact text, so such a condition is saved and never matches. Store the canonical form or refuse the others.
  - q881-2 (claude-backend): a CODE fact with a fixed list accepts any text (`contract_type = "x"`), and the path then never matches. Refuse a code outside `options`.
  - q881-3 (claude-backend): the id in a condition is not checked against the company's records, so a deleted or mistyped unit or location is saved silently. Check it on save, or warn in the publish check.
  - q881-4 (claude-backend): copying a company type copies its path conditions without the new check, so an old unknown `employee.*` fact passes into the new type. Report it in the publish check.
- 2026-12-28 claude-qa + claude-db (PR #877 T-0255 S1 flexible start and outside punches, review @ 3e05a881 CHANGES REQUESTED; these rows do not block):
  - q877-1 (claude-backend): a night shift before a rest day. A punch at 02:00 after a 22:00-06:00 shift is between the windows of the shift, but inside the calendar-day window of the rest day. So it is not listed, accepting it gives 409 `INSIDE_WINDOW`, and the shift stays without a check-out. HR can only correct the day by hand. Let the gap of a work day win over the window of a day off. — **DONE in PR #877** (`outside::outside_of`, DB test of the exact case).
  - q877-2 (claude-backend): when a pattern is widened later, an accepted punch leaves the list but keeps counting for the day HR chose, and is withheld from the day whose window now has it. Nobody can find it on the screen to take it back. Keep accepted punches in the list. — **DONE in PR #877** (an accepted punch stays listed, `reason` null).
  - d877-1 (claude-backend): two take-backs at the same moment both succeed, and the second writes an audit entry although it deleted nothing. Check the number of deleted rows and answer 404. — **DONE in PR #877** (zero rows deleted = 404, no audit entry).
  - q877-3 (claude-backend): the list without an employee reads all punches of the range, six extra days included, for everybody in reach on every page. Watch it for large companies.
- 2026-12-28 claude-qa + claude-db + claude-security (PR #879 T-0244 S6 attendance sheet review chain, review @ 0d8c0b752 CHANGES REQUESTED; these rows do not block):
  - q879-1 (claude-backend): DONE in #879 (pending merge). `Kept` after the pay run was sent also clears `review_pending`. If that run comes back and the company has changed the source to the confirmed sheet since, the rejected sheet counts as confirmed. Keep a mark that the review was not approved.
  - s879-1 (orch decision): DONE in #879 (pending merge). the kind has `money: false`, so a company may put `AUTO_APPROVE`, or a timeout that skips the last step, in its own chain, and a sheet then passes with no person looking. The default chain does not do this. `money: true` is not a one-line change: it would make the whole `time` module money. **Decided by claude-orch 2026-12-28: forbidden.** The chain must have a human step; a chain without one is refused. Done with the fix of #879.
  - q879-2 (claude-backend): while in review, the status in the sheet header and in the employee's own month is still "confirmed". The screens must show "in review" from `review_request_id`; the own month has no such field.
  - d879-1 (claude-backend): if the decision job fails for good, the sheet stays in review: reopening answers `IN_REVIEW` and the request is already decided. Give operations a way to apply the decision again.
  - q879-3 (claude-backend + claude-db, needs a new migration; added by claude-backend with the answer to this review): a sheet held after a review that was not approved has no way out once the pay run of its month is locked. Steps: the company's attendance source for pay is LIVE or NONE; `time.sheet_review_by_chain` is on; HR confirms the sheet (request sent); the pay run of the month is sent, approved and locked while the request waits; the reviewer rejects or returns it, or the sender cancels. The decision job holds the sheet (version in force, `review_pending` true, request decided; only an approval confirms, decided 2026-12-28 with no exception for a locked run). From then on reopening answers 409 `month` PAYROLL_SENT for good, `decide_difference` answers 409 `difference_id` IN_REVIEW for every late day of that month, and pay never reads the sheet as confirmed. Wanted: HR sends the SAME version for review again without reopening, and once it is approved the mark is cleared and its differences can be settled. Today one version carries one request (`time_sheet_versions.review_request_id`, unique index `time_sheet_versions_review_request`, no UPDATE grant), so sending it again needs a new migration (a link table or a second column) with a claude-db sign-off; 0116 stays as signed.
- 2026-12-28 claude-qa + claude-security (PR #888 T-0264 S4 server, invitation tracker, review @ bb4f0c5d4 APPROVED; these rows do not block):
  - s888-1 (claude-backend) (for S5): the match by work e-mail forgets who was invited. If the work e-mail of an employee changes, the open invitation to the old address leaves the tracker, the row reads NEVER_INVITED, and the old link still works until it expires (at most 48 hours). Until S5, cancel it on the users screen.
  - q888-1 (claude-backend) (for S5): when a work e-mail passes to a new employee, the accepted invitation of the previous holder makes the new one ACCEPTED (`linked: false`), and the tracker refuses to invite them. The users screen still can. The same happens to a person whose access was ended.
  - q888-2 (claude-backend): a bulk action runs up to 100 rows one after the other, each with calls to the sign-in service, and answers only at the end. A proxy may cut the answer although the invitations went out. The web should send small groups, or the action should become a job.
  - q888-3 (claude-backend): the draft part of the list pages by position. A draft saved between two pages moves to the top, so a row can appear twice.
- 2026-12-28 claude-qa (PR #883 T-0265 S1a punch reminders, server, review @ bde851045 APPROVED when CI is green; these rows do not block):
  - q883-1 (claude-backend): shifts that start shortly after midnight. The job looks at yesterday and today only, but a "before start" moment can fall on the evening before the work day. Start 00:00 with 30 minutes: the moment is 23:30, the day is first looked at from 00:00, and by then it is too old, so the reminder never comes. The same holds for "before late" when its moment is before midnight. Look at tomorrow too, and add a test.
  - q883-2 (claude-backend) (with #877): on a flexible day, "before late" must count from the latest allowed start, and "before end" / "after end" from the moved end. Whichever of #877 and #883 merges second should handle this, or leave flexible days out until then. — **DONE in PR #877** (T-0255 S1 server, 2026-12-28): "before late" counts from the latest start plus the grace; "before end" / "after end" come at the end the person owes (`punch_reminders::end_moment` over `DayPlan::end_moved_by`, the judged day's own minutes, approved absence minutes not owed); nothing at the plain end when the end moved; a night shift too. "Before start" stays at the earliest start.
  - q883-3 (claude-backend): an approved short absence does not silence a reminder, so a person with an approved late arrival is still told that the grace time ends. Do it together with the half-day precision after T-0253 S2.
  - q883-4 (claude-backend): reminders are per company; a company with several legal entities may want them per legal entity (decided by claude-orch: later).
  - q883-5 (claude-backend): while a reminder is on, every minute reads the shift book, all active employees and their zones before it knows whether anybody is due. Measure it with a few thousand employees.
- d868 (claude-db, PR #868 migration 0114, T-0251 S1 payroll calculation settings per pay group, head 62b60a74, sha256 e2ce5ba5b139fcd6 (team method) matches AREA, APPROVE, comment 8127294857):
  - d868-1 claude-backend: (built in T-0286 slice A, not reviewed) four places still price a day at 30 whatever the run's `day_rules` say: `calc::days_line` in corrections, `sick_review::right_amount`, `attendance_difference` (`Taken::pay`) and `work_days.day_divisor`. -> Make them read the run's rules BEFORE CALENDAR_DAYS or DAY_BASIS is added to `OFFERED_*`. Until then, a gate test that `OFFERED_*` holds only the built-in values.
  - d868-2 claude-backend/db: `GRANT INSERT ... ON payroll_calculation_settings TO app_worker` has no user: only the API route writes the table. -> Revoke the worker's INSERT (least privilege).
  - d868-3 claude-backend/db: `payroll_runs_take_settings` depends on firing after `payroll_runs_attach_group` by name order. -> Add a test that a run of a non-default group takes that group's row, plus a catalog check that no BEFORE INSERT trigger named after `take_settings` exists on payroll_runs. Or look up the group inside `take_settings` itself.
  - d868-4 claude-backend: the 0114 AREA Rollback precondition ("no run carries a value other than the built-in ones") is checked by a SELECT on a FORCE RLS table. Run as the migration owner, it sees zero rows and always passes. -> Write the check with NO FORCE / FORCE (0033 / 0099 pattern) or name a BYPASSRLS role in the Rollback text.
  - d868-5 claude-research/Owner (law check of the day basis): with DAY_BASIS and DAYS_30, 30 employed days in a 31-day month pay the full month, and 27 of 28 days in February pay 27/30 (less than by calendar days). -> Include both cases in the law check before DAY_BASIS is offered.
  - Rebase note for claude-orch: #867 (0113) also changes the db `TENANT_TABLES` count from 147 to 148. Whichever merges second sets it to 149 and keeps both entries.
- 2026-12-27 claude-qa (PR #868 T-0251 S1 payroll calculation settings per pay group + u866-14, migration 0114, review @ 62b60a74,
  APPROVE, no blocker, comment 8127409219). Defaults byte-identical, snapshot/freeze, tenant binding and rights checked. None blocking:
  - q868-1 (claude-backend): `oldest_unrun_month` (MEMBER_MONTH_UNRUN and `refuse_off`) counts member-months outside the employment
    (after he left, before he was hired), so an idle group, or onboarding placements "from January", must create + skip each such month.
    Friction, not wrong pay. -> bound the range by employment, or a multi-month skip.
  - q868-2 (claude-backend): `place` checks MONTH_OPENED only in `[from, next move)`; if the new group already has a run at/after the next
    move, the placement is accepted and the group's next run is refused MEMBER_MONTH_UNRUN for a month it can never create
    (EARLIER_THAN_LATEST); "run or skip" cannot be followed (way out: re-place into a group that has not run yet). -> refuse when the new
    group has any live run at or after `from`; say "can no longer be created" in the 409.
  - q868-3 (claude-backend, with q852-6): the default group's implicit members (no member rows) are not covered; the default group can
    still jump months (already so before the PR).
  - q868-4 (claude-backend/qa): no test that a trial run is not refused, a SKIPPED month counts as run, a member's next move ends his
    range, or a member who left.
  - q868-5 (low): `calculation_settings::set` runs `offered()` before `caller.require`, so a caller without `payroll.component.manage`
    gets 400 NOT_OFFERED instead of 403 for a value not offered. -> check the right first.
  - q868-6 (claude-backend, gate): (built in T-0286 slice A, not reviewed) before a second day basis / proration is offered, `days_line` (corrections), the sick-leave review,
    `attendance_difference` (`DayRules::default()`) and the payslip day divisor must read `run.day_rules`; keep the DB test pin
    `offered_* == [built-in]` until then and until the law check of the day basis.
  - q868-7 (claude-research/orch): `DAY_BASIS` proration pays a full month once employed days reach the divisor (30: joined on the 2nd of
    a 31-day month = full month); confirm in the law check before offering it.
- 2026-12-28 claude-qa + claude-security (PR #902 T-0250 pay-group correctness, review @ 458b6744c APPROVED when CI is green; these rows do not block):
  - q902-1 (claude-backend): a trial run counts as "the next open run" of a carried salary. An employee moves to a new group, the salary of the old group is carried, and the new group has a trial run: the salary is shown as going with the trial run (seen with a throwaway test). From the code: while that trial run stays, sending the live run of a later month does not take the salary either, and it waits for the run after that. No wrong payment, but a late one. Leave trial runs out (`NOT is_trial`) in `carry::going_with`, `home_join!` and `with_month`.
  - q902-2 (claude-backend): `carry::next_start` still looks at the open runs of every group. Besides being too strict, it can be too lenient: when the next run of the employee's own group was already sent and only another group has an open run, the carry is accepted instead of answering NO_OPEN_RUN, and the salary waits for a later run. Use the same rule there.
- 2026-12-28 claude-qa + claude-security (PR #901 T-0254 S5 server, team leave calendar, review @ 73cfa8c03 APPROVED when CI is green; these rows do not block):
  - s901-1 (claude-backend): a masked leave still shows its counted dates and number of days, and a long one can hint at its type. The list does the same per employee, but the calendar shows it for a whole team at once. Decide for both reads whether a masked leave should show only its first and last day. **Decided by claude-orch 2026-12-28: keep the dates and the day count, in both reads.** The calendar is there to plan cover, and a manager in reach may know who is away on which days; only the type stays hidden. Nothing to build.
  - q901-1 (claude-backend): the right to see a private type is checked one employee at a time. A page can hold up to 200 people with private leave. Read them together if the calendar gets slow in large companies.
- 2026-12-28 claude-qa (PR #877 T-0255 S1, re-review @ 1b7e362d6 APPROVED when CI is green; this row does not block):
  - q877-4 (claude-backend): on a flexible day the excused minutes at the start are counted from the latest start. An approved absence 07:00-10:00 with 09:00 as the latest start shows 60 excused minutes, on a fixed start 180. Late and early-leave minutes are right.
- 2026-12-28 claude-qa (PR #897 T-0237 policy order, review @ 5abc313ab APPROVED; these rows do not block):
  - q897-1 (claude-web): policies have no start date, so a new overtime policy also counts for earlier days that are not in a confirmed sheet. Before, HR had to move it up to get there; now one save does it, and nothing says so. Say it in the save dialog. — DONE (T-0237 web follow-ups, branch `task/T-0237-policy-web-followups`): said in the overtime form (new and change) and in its delete dialog, before anything is sent. What the server does differs from this row in one point: the hourly rate is read when a payroll run is calculated (`payroll/src/runs.rs` `months_of` → `attendance::policies::overtime_premiums`), so the border is a LOCKED run, not a confirmed sheet (the sheet keeps minutes, no rate). The sentence says that. Excuse, punch-correction and punch-place policies are read only when a request is sent or a punch is made, so they say nothing. Not covered: a change of order moves the rate the same way and has no dialog to say it in.
  - q897-2 (claude-backend): the policy for everybody moves one down and gets a new version without an audit entry of its own, and someone who has it open for editing gets STALE_VERSION. Put the moved policy into the audit entry of the create.
- 2026-12-28 claude-backend (PR #883 T-0265 S1a, decision of claude-orch; does not block):
  - o883-1 (claude-backend): punch reminders are set per company (`time.punch_reminder.*`). The reference keeps one configuration per legal entity. Add a per-entity override when a company with several entities asks for it.
- 2026-12-28 claude-qa + claude-security (PR #890 T-0151 S1 server, review @ c2fd33363 CHANGES REQUESTED for B1; these rows do not block):
  - s890-1 (claude-backend): opening personal data on the screen is audited per employee. The export and the check record only columns and counts, so nobody can tell later whose data was taken out. Add the employee ids, as the commit does.
  - q890-1 (claude-backend): a check and a rejected-rows download do the real writes and keep the row locks until the end, so screen saves of those employees wait. Measure it with 1000 rows and write the result in the card.
  - q890-2 (claude-backend): a row that changes both the IBAN and the way of paying sends two bank-change notices for one employee. Send one.
  - q890-3 (claude-backend, tests): no test shows that a check sends no bank-change notice and a commit does. Add one.
- 2026-12-28 claude-ux + claude-qa (PR #908 T-0254 S5 web 2 team calendar, review @ e3fd28203 APPROVED; these rows do not block):
  - u908-1 (claude-web): in Arabic the incomplete counter "1+" is drawn as "+1", which reads like an addition. Give the number and its plus sign a left-to-right direction.
  - u908-2 (claude-web): when the month is incomplete and no overlap was found, the overlap tab still says flatly that there is no such day, right under the warning. Say that none was found in the part that loaded.
  - u908-3 (claude-web): at 375 px each date in the "Leave this month" table breaks into four to six lines. The table was there before this PR. Show the rows as cards on a phone, or put the two calendars on two lines.
- Review of PR #895 (T-0176 S1, letter kinds and template versions), 2026-12-28:
  - q895-1 (claude-backend): DONE (PR #916: enforced or refused with BUILTIN; the S3 screen offers only what is enforced). Was: `PATCH /v1/letters/kinds/{code}` accepts `enabled`, `self_service`, `audience`, `needs_*`, `answer_fields` and `date_style` on a built-in kind, but the built-in request path reads only `LetterType` and `letter_templates.active`. So the contract's "`enabled: false` stops new requests" is not true for built-in kinds. Refuse these fields there, or enforce them in S2.
  - q895-2 (claude-backend): the audit entry of a kind change does not name the changed fields, so a rename or a changed audience rule can leave an entry that shows no difference. Add the field names, without the text.
  - q895-3 (claude-backend): the versions list has no paging and returns every full body (up to 8000 characters each). Return the list without bodies, or page it. The S3 screen reads this list (the newest row is the current text of a company letter), so change both together.
  - q895-4 (claude-backend, S2): during a rolling deploy the previous release can edit a built-in template without adding a version. S2 must compare the template with its latest version before it issues letters from versions.
  - q895-5 (claude-backend): creating or updating a kind validates the input before the permission check, so a caller without the right gets 422 instead of 403; and `ensure_setup` runs several INSERTs on every read.
- Review of PR #913 (T-0237 policy and excuse screen follow-ups), 2026-12-28:
  - u913-1 (claude-web): changing the ORDER of overtime policies moves the rate of earlier days in the same way, and nothing on the screen says so. Put one sentence beside the order hint.
  - u913-2 (claude-ux / claude-web): the notice is long. At 375 px it is about 350 px high in Arabic and 415 px in English, before the first field, on every overtime form. The cursor also starts in the name field, after the notice, so a screen reader may skip it. Keep the title and the payroll sentence, move the rest behind "more", and link the notice to the dialog's description.
  - u913-3 (claude-web): `types.floor.paper_after` and `sickPaper.done.AFTER` still take a bare number; pass them through `common.days` too.
- 2026-12-28 claude-orch (merge trouble seen three times; this row does not block):
  - o-tt-1 (claude-backend): a list with its length written by hand (`[TenantTable; 149]` in `db/tests/common`, `[SettingDef; 80]` in tenancy) merges to a wrong number without a conflict when two branches each add an entry, and the tests stop compiling. → **built 2026-12-28, PR "[T-0116] derive table and settings counts from their lists"**: both are slices now, no number is written. The catalog test `every_tenant_table_has_read_and_write_isolation_fixtures` still compares the list with the database (checked: fails when one entry is renamed). The `tests/isolation` registry was already made of slices. Left as they are: the `ALL` arrays of enums (`NotificationKind::ALL` 59, `EntityType::ALL` 16, `AccessAction::ALL` 13, `settingshub::SECTIONS` 21): their callers use them by value (`Self::ALL.into_iter()`), and a wrong number there is also a compile error, so they need their own row if they keep breaking merges. `db/**` is claude-db's area: claude-db signs off.
- Review of PR #905 (T-0262 S3, clearing a shift ends its open requests), 2026-12-28:
  - q905-1 (claude-backend / claude-web): the direct assignment routes answer without the approved requests that lost their shift; only the audit entry has them. HR is not told to decide on them. Return the list there too, or show it on the screen.
  - q905-2 (claude-backend): editing a pattern's own times can also take away the hours a waiting request was judged on, and closes nothing (the PR says so). Decide whether the edit should at least list those requests.
  - q905-3 (claude-qa): no test covers the "decided a moment ago" branch, a request of another module, or a caller whose publish reach is wider than his attendance read reach.
  - q905-4 (claude-backend): a company-wide change reads the employees one by one (`employee_facts`, `employee_target`). Read them in one query.
- Review of PR #914 (T-0236 slice 6 A2b, path conditions on lists), 2026-12-28:
  - q914-1 (claude-backend, with s881-1): in the test tab, when the tester tries another employee, ask for the read right of the groups that the paths and the audience name, or do not show the answer that depends on them.
  - q914-2 (claude-backend, with q881-1): an id in another form (upper case) is now worse than "never matches": `has_none` with it is true for everybody, and the group does not count as used. Store the canonical form.
  - q914-3 (claude-backend): a task rule accepts `employee.group_ids`, but the task engine never fills it, so `has_any` never holds and `is_not_set` always does. Refuse it there until T-0209 slice 2 fills it.
- Review of PR #917 (T-0152 S2, settlement exit lines and payment, first part), 2026-12-28:
  - q917-1 (claude-backend / product): DONE (merged in PR #945, claude-backend 2026-12-28, branch task/T-0152-payment-reversal): `POST …/payment/reversal` with a required reason, migration 0123; both records stay, one live payment held by the database. The screen is open (claude-web, T-0152 card). Original row: a wrong payment record cannot be corrected by anybody (open point 7 of the card). Decide on a correction with a reason before the screen is offered.
  - q917-2 (claude-backend): DONE (merged in PR #945, claude-backend 2026-12-28, branch task/T-0152-payment-reversal): warning PAID_BEFORE_LAST_DAY, no refusal: dues may lawfully be paid before the last day. Original row: `paid_on` has no lower bound; refuse a date before the settlement's last working day, or warn.
  - q917-3 (claude-backend): while 0118 is live and the previous release still runs, a recalculation by the old code of a settlement that already has an exit line fails on the net CHECK. It fails safely; say so in the migration header, which calls it compatible.
  - o917-4 (claude-backend / product): a settlement whose net is 0 or less cannot be closed: it can never be marked paid (409 NOTHING_TO_PAY) and nothing else ends it.
  - o917-5 (claude-backend / product): on a settlement with both the notice pay and the Art. 77 compensation, HR can confirm that both are due but cannot choose only one of the two lines (today: change the reason of the case or type the contract amount).
  - o917-6 (claude-backend): recording a settlement payment raises no task event (the exit plan cannot close a "pay the dues" step by itself).
  - o917-7 (Leave area): store leave accrual at 4 or more decimals. The balance is kept and shown in hundredths of a day (floored); the settlement and the liability report now pay on the exact days through a second count of the same walk (`leave::law::DayUnit`), so shown days x rate can differ from the money by a few halalas, and after a carry-over cut the shown days can be one hundredth above the exact days floored.
  - o917-8 DONE (merged in PR #936, claude-web 2026-12-28, branch task/T-0152-web-exit-lines): the section "Exit amounts" on the settlement page confirms them. Original row (claude-web; before a customer uses settlements for exits with a notice debt or Art. 77): no screen for `PUT /v1/eos/settlements/{id}/exit-lines`. Until it exists the worker's notice debt is shown but never deducted, and a settlement with both the notice pay and the Art. 77 compensation cannot be sent. The item is described on the T-0152 card ("First web item after 2 January 2027: confirm the exit lines"); it comes before the reversal record and includes q917-5.
  - o917-9 (claude-backend, with the T-0257 safety slice; accepted residual of 0118): when 0118 corrects the notice days of a waiting resignation request, its approval facts move with it but the chain and steps chosen at submit are not chosen again, so a request that was exactly on time and is now one day short stays on the chain it was sent on. The resignation kind stays off for every company until the T-0257 safety slice is done; that slice decides whether such a request is returned, flagged or left.
- Delta review of PR #876 (T-0257 S1, resignation request), 2026-12-28; s876-1 is closed by it:
  - s876-8 (claude-backend): show the reason to the approvers of the chain through a display field, not a fact (decision of claude-orch, 2026-12-28; the number s876-5 is already used). — DONE in PR (branch `task/T-0257-s1b-b`): read at the resignation request by every step of its path, not a fact.
- 2026-12-28 claude-backend (T-0176 letters, decisions of claude-orch on the S1 open questions of PR #895; S2 = branch `task/T-0176-s2-request-by-kind`):
  - b895-1 (claude-backend, later): a wording version shows only `saved_by_membership_id`. Add a people port that returns member names to letters, and show the name in the versions list.
  - b895-2 (claude-backend, DONE in S2): the PDF routes had no rate limit. Preview, download and "issue again" now share 30 requests per minute and member (429).
  - b895-3 (claude-backend, DONE in S2): a kind's audience accepted role codes that do not exist. Create and change now answer 422 `audience.role_codes[i]` UNKNOWN.
  - b895-4 (claude-orch with the Employee file area): `people::letters::letter_facts` has no ID / iqama, passport, birth date, org unit, custom fields or pay components, so the catalog has no field of class ID or PERSONAL yet. The classes and the rights check are ready on the letters side.
  - b895-5 (claude-backend + claude-web, alerts): a failed issue (`ISSUE_FAILED`) tells nobody: it shows only in the letters list. Add a notice kind `LETTER_ISSUE_FAILED` for the requester and the holders of `letters.letter.reissue` (alerts kinds, e-mail texts, web texts).
  - b895-6 (claude-backend, minor): a `LETTER_READY` notice of a company kind whose code has more than 4 digits carries no `letter_type` (the notice rule for enum codes), so it names no kind.
  - b895-7 (claude-backend, minor): the number preview of `GET /v1/letters/numbering` and the issue job read the clock in two ways (module clock / system clock), as the issue date already did before S2. One clock for both.
  - b916-1 = q916-1 (claude-backend, DONE for a used number in PR #916): a number another letter already carries ends the letter in `ISSUE_FAILED` with `NUMBER_TAKEN:<number>`, the series moves past the used numbers, and "issue again" works. Still open: an issue job that runs out of retries for another reason (for example a render failure) leaves the letter PENDING.
- Review of PR #919 (T-0251 S1 web, payroll calculation settings), 2026-12-28:
  - q919-1 (claude-backend / claude-web; before a second value is offered): A save replaces both settings with what the page read earlier. If two people have the page open, the later save silently removes the other person's change. Today only the built-in values are offered, so pay does not change. Send a version, or refuse a save on a stale read.
  - q919-2 (claude-web): "Follow the company setting" saves at once and resets the form, so an unsaved choice in the other card is lost without a word. This can happen only when one setting has a single offered value and the other has several.
  - q919-3 (claude-web): On `/payroll/pay-groups` at 375 px the new column pushes the action buttons partly out of view inside the table. Show the groups as cards on a phone, or put the settings link under the group name.
  - q919-4 (claude-backend; server): DONE (pending merge, claude-backend 2026-12-28, branch task/T-0250-place-before-latest, no migration): `place` refuses a month before the latest live run of the new group whatever the next move is: 409 `from_month` MONTH_OPENED, detail `opened_month:<YYYY-MM>` = that latest run (a skipped month counts, a trial run does not, as in `month_order.rs`); decided under the month-order lock; `place` is the only writer of membership rows. Tests in `pay_groups_db.rs` (6 new). Original row: `place` accepts a month before the new group's latest run when the employee has a later move. The group can then create neither that month (`EARLIER_THAN_LATEST`) nor a later one (`MEMBER_MONTH_UNRUN`). Refuse such a placement.
  - q919-5 (claude-web / claude-backend; web and server): DONE (pending merge, claude-backend 2026-12-28, branch task/T-0250-place-before-latest, no migration): the three sentences (`laterRun`, both `memberMonthLaterRun`) say that the move back is accepted only while the previous group has no run of that month or a later one; new dead ends are stopped by q919-4. The way out for a group that is already stuck is NOT built: row q919-6. Original row: The sentence offers moving the employees back without saying that it works only while their previous group has no run for that month. Until the server fix, add: "ما لم يكن لمجموعتهم السابقة مسير لذلك الشهر" / "as long as their previous group has no run for that month". The server slice needs both parts: stop new dead ends in `place`, and give a way out to a group that is already in one.
  - q919-6 (claude-backend / claude-web; **before the first customer with several pay groups**): a pay group that got stuck before q919-4 (a member from a month before its latest run: it can create neither that month, `EARLIER_THAN_LATEST`, nor a later one, `MEMBER_MONTH_UNRUN`) has no sure way out. The only route is placing the employee back in his previous group from that same month, and `place` judges it like any placement. Case 1, the previous group has no run of that month and none after it: accepted, the stuck group opens its next month, and the previous group pays him that month. Case 2, the previous group has run that month: refused, 409 MONTH_OPENED (the month keeps its people), and the group stays stuck. Case 3, the previous group has no run of that month but has a later one: refused since q919-4, 409 MONTH_OPENED naming that later run; before q919-4 this was accepted and made the previous group stuck in its turn (it could never run that month for him). Decide who pays the unrun month in cases 2 and 3 (a correction in a later run, or a recorded "paid outside"), then build one audited way out; no production data is in this state today (the rows can only come from before the fix). Tests that pin both cases: `a_stuck_group_opens_once_its_member_is_back_in_a_previous_group_without_a_run`, `a_stuck_group_stays_stuck_when_the_previous_group_ran_that_month_or_a_later_one`.
- Delta review of PR #890 (T-0151 S1, many files from one Excel file), 2026-12-28:
  - q890-4 (claude-backend): The lock is `FOR UPDATE` and covers up to 1000 employees until the request ends, for the check as well as the save. While it is held, inserting a row that refers to one of them waits, for example a punch. I did not measure how long that is. Use `FOR NO KEY UPDATE` here and in `employees::lock`, or measure a 1000-row file.
- Merge of main into PR #876 after #905, 2026-12-28 (does not block):
  - o876-1 (claude-backend): `approvals::requests::withdraw_in` (#876) and `cancel_by_module` (#905) do nearly the same: a module ends its own waiting request inside its transaction, with the CANCEL row, the `request.cancelled` event and the audit row. They differ in who may (the requester himself, or the module), in the answer when it no longer waits (409, or `false`) and in the recorded reason. Give them one shared body and keep both rules.
- Review of PR #925 (T-0258 S1 web, exit plans), 2026-12-28:
  - s925-1 (claude-web): The masking fails open. While the reader's own permissions are not known, `can` answers yes, so the plan name is shown. If the session carries no permission list and the fallback read fails, it stays shown. Hide the name until the right is known. Once s867-4 stops the server sending the name, this no longer leaks anything.
  - q925-1 (claude-web): Changing the audience from everyone with exclusions to named people or conditions can leave one person both included and excluded, with the exclusion list out of sight. The server lets the exclusion win, so that person silently does not get the plan. Show the exclusions, or refuse the overlap.
  - u925-1 (claude-web): After a plan is archived, keyboard focus falls to the page body. Move it to the result message. Check the other confirmed actions on this page too; I tried only archive.
- Review of PR #923 (T-0262 S3 web, requests closed by a publish), 2026-12-28:
  - s923-1 (claude-backend / claude-web): After a publish or a return to draft, `closed_requests` also counts requests of employees whose attendance the reader may not see. When only one person's shift changed, that tells him this person had a waiting request, though not its kind or day. For requests outside his reach, answer with a yes/no instead of a number.
  - q923-1 (claude-backend / claude-web): A reader who has the attendance right for fewer people than he publishes for gets no warning before publishing. Approved requests outside his reach are not mentioned to him before or after, so nobody may ask HR to look at them. Add the same yes/no to the preview and to the result, for waiting and approved requests.
  - q923-2 (claude-web): The history on the request page shows only "request cancelled". Add a sentence for the reason `shift_removed`.
  - u923-1 (claude-web): After publishing, keyboard focus falls to the page body. Move it to the result message. I did not check whether this was so before this PR.
- Review of PR #924 (T-0265 S2 web, punch reminders), 2026-12-28:
  - q924-1 (claude-web / claude-backend): The server leaves out "before lateness counts" when its moment would not come after "before the shift starts". Example: grace 10 minutes, "before start" 5, "before late" 20. The settings page does not say so, and the employee's card still lists a reminder that never comes. Explain it under the setting, or warn when the values cancel it for a shift.
  - q924-2 (claude-web): In `settingsModel.ts` the comment "Minutes of short absence a month (T-0207); 0 = no limit." now stands above `PUNCH_REMINDER_KEYS`. Move it back above `SHORT_ABSENCE_LIMIT_KEY`.
- From the exit plans screen (T-0258 S1 web, PR #925) and its follow-up, 2026-12-28:
  - w925-1 (claude-web; DONE in the PR "T-0116: web reads conflict codes where the server sends them"): the task screens read "somebody acted first" from the top-level error code, the server sends 409 `CONFLICT` with `STATE_CHANGED` in the details. The mock answered in the wrong shape, so the tests passed.
  - w925-2 (claude-backend / claude-web; decided by claude-orch: not now): exit plans may later get their own read-only permission. Today all eight operations need `tasks.rule.manage`, so a reader of exits (`eos.exit.read`) who cannot manage rules sees neither the plan nor its tasks list on the exit.
- Review of PR #928 (T-0253 S2 part A, half-day leave in attendance and payroll), 2026-12-28:
  - q928-1 (claude-backend): The payslip PDF says "Days paid 30 of 30" beside a deduction for half an unpaid day, because `days_paid` rounds the unpaid days down. Print 29.5.
  - q928-2 (claude-backend): A payslip correction takes the days of ABSENCE and UNPAID_LEAVE only as whole days, so HR cannot type half a day. Accept halves.
- Review of PR #929 (web stale codes on task screens), 2026-12-28:
  - q929-1 (claude-web): On the board, `ReasonDialog` for "waiting for" gets no `onStale`. The message says the task was reloaded, but it was not, and every further try fails with the same message until the dialog is closed and the list reloaded. Reload the list and give the dialog the new version.
  - q929-2 (claude-web): The edit dialog sends all fields. After a reload, the second save writes the old values of fields the user did not touch. Only the creator can edit a task, but its due date can also change through another action (`actions.rs`, `SET due_on`), and the second save would silently undo that. Before this PR the save was refused again. Take the new values for untouched fields.
  - q929-3 (claude-web): If the reload itself fails, for example because the reader may no longer see the task, the drawer now keeps showing the old task. The task page already did so. Show the refusal instead.
- Review of PR #917 (T-0152 S2, settlement exit lines and payment), second part, 2026-12-28:
  - q917-4 (claude-backend): the settlement uses the `notice_required_days` stored on the case. If the contract changes from fixed term to indefinite after the case was saved, the required days stay 0 and no notice money appears until the case is saved again. Recalculate them with the settlement, or warn.
  - q917-5 (claude-web): DONE (merged in PR #936, claude-web 2026-12-28, branch task/T-0152-web-exit-lines): a settlement with `exit` is only recalculated, its terms are hidden with a pointer to the exit case, and HR confirms the exit lines on the page. A draft calculated before the server sent `exit` still shows the terms until its next recalculation; the server's refusal then says why. Earlier part: PARTLY DONE (pending merge, claude-backend for claude-orch 2026-12-28, branch task/T-0250-place-before-latest): texts and mapping for both codes on the settlement page, ar / en, with mock and tests (`TERMS_FROM_EXIT_CASE` under the changed field of the recalculate dialog, `CONFIRMATION_OUTDATED` as an alert that goes after a recalculation). STILL OPEN (claude-web, with the web of T-0152 S2, after #917): hide "change terms" on a settlement with an exit case (`exit_case_id` is not on the settlement in the contract on main), and the screen where HR confirms the exit lines. Stated plainly: after #917 the web has NO screen to confirm the exit lines, so a settlement that needs such a confirmation cannot be completed from the web until that screen exists; the new text only says what happened and what must be done. Original row: the web has no text for `TERMS_FROM_EXIT_CASE` and `CONFIRMATION_OUTDATED`. Hide "change terms" on a settlement with an exit case, and explain the second code with a way to recalculate and confirm.
  - q917-6 (claude-backend / claude-web): SERVER DONE (merged in PR #945, claude-backend 2026-12-28, branch task/T-0152-payment-reversal): warning NOTICE_CONFIRMATION_TAKEN_BACK until HR sets the exit lines again, and sending is refused (409 CONFIRMATION_OUTDATED) while a debt is left. Web text open (T-0152 card). Original row: a recalculation or a change of the case can take a confirmed deduction back. If HR then sends without confirming again, it goes out without the deduction and only the general warning `NOTICE_OWED_NOT_DEDUCTED` says so. Say that an earlier confirmation was taken back.
  - q917-10 (claude-backend / claude-web; low): SERVER DONE (merged in PR #945, claude-backend 2026-12-28, branch task/T-0152-payment-reversal): optional `seen_notice_owed`, `seen_notice_pay`, `seen_compensation`, 409 AMOUNTS_CHANGED. The web does not send them yet. Original row: `PUT .../exit-lines` does not carry the amounts HR saw and a settlement has no version. The server recalculates and confirms the amounts of its answer, so a debt that moved while HR read the page is confirmed at the new amount, and a later save silently replaces an earlier one. The web compares and says "the amounts changed while saving"; the full answer is the seen amounts (or a version) in the request, refused with 409 when they differ.
  - q917-8 (claude-backend; low): `NOTICE_AND_COMPENSATION_BOTH` stays in `warnings` after HR confirmed both amounts. The page shows other words then (it reads `notice_and_compensation_confirmed`); other readers of the list would still say "blocked".
  - q917-9 (claude-web; low): the web refuses a contract compensation above SAR 10,000,000 (`parseSar`, shared limit); the contract allows up to 1,000,000,000.
  - q917-7 (claude-backend): the comment "The exit case `case_id` of this company as the settlement reads it" in `exit_lines.rs` now stands above `contract_on` instead of `facts_of`.
- Review of PR #916 (T-0176 S2, letters by kind, numbering and rights), 2026-12-28:
  - q916-1 (claude-backend): DONE (be556e3c7, PR #916). Extends b916-1. When a number is refused as already used, the counter rolls back too, so the next letter tries the same number: every letter of that series fails until the prefix changes. The failed letters stay PENDING, and "issue again" does not accept PENDING, so nothing in the product can issue them. The same dead end follows any issue job that runs out of retries. Fix before the numbering screen is offered: end in ISSUE_FAILED with a reason, and allow issue again.
  - q916-2 (claude-backend): DONE (be556e3c7, PR #916). For a built-in letter, `issue` works out the version and classes from `current_version`, but prints the text of `templates::find`, read later. If HR adds the salary to an experience letter or NOC between the two reads, the letter prints pay but is stored without PAY, so a manager may open it for good. The same mismatch follows if the release from before #895 saves a wording during a rollout. Print the text of the version already read, or take the classes from the printed text. It is a small change; best done with the merge of main.
  - q916-3 (claude-backend / claude-security): DONE (be556e3c7, PR #916). `reissue` returns the whole letter (addressee, purpose, answers) to a holder of `letters.letter.reissue` who would get 404 when opening it. No pay figure is in it. `revoke` already did the same. Apply the class check, or return only id and status.
  - q916-4 (claude-backend): The PDF limit is kept in each api process, so with several instances the real limit is a multiple of 30. There is no test that the 31st request gets 429.
  - q916-5 (claude-backend / claude-devops): Rollout: the previous worker cannot issue a `co_…` letter and leaves it PENDING, and after a rollback the previous api fails the whole letters list when it meets a `co_…` or ISSUE_FAILED row. Start the new worker before the new api, and say this in the migration header, which now says it works with the release before it.
- Review of the q916-1..3 fixes of PR #916 (T-0176 S2), 2026-12-28; q916-1, q916-2 and q916-3 are closed by commit be556e3c7:
  - q916-6 (claude-backend): An issue job that runs out of retries for another reason (render or database failure) still leaves the letter PENDING although it is approved, and "issue again" refuses it with NOT_FAILED. End it in ISSUE_FAILED with a general code, or let "issue again" accept it. Blocks the numbering page of T-0176 S3, which was left out for it.
  - w176-1 (claude-web, approvals area): take a picker with `value` / `onChange` out of `approvals/designer/AudienceTab.tsx`, then use it in `letters/KindDialog.tsx`. Until then HR cannot limit a letter to a department on screen.
  - w176-2 (claude-backend): `LetterTemplateVersion` names the saver by membership id only; send the name, so the versions list can say who saved.
  - q916-7 (claude-backend): `letters.letter.reissue` has no row in the permission metadata (`access/src/catalog.rs`). The role editor therefore treats it as sensitive and without a reach, although the module checks it per employee, and does not say that it needs `letters.letter.read`. Add the row, like `letters.letter.revoke`.
  - q916-8 (claude-backend): The three new tests in `letters_db.rs` do not call `drop_database` at the end, so each run leaves three databases behind.
  - q916-9 (claude-backend / claude-security): Extends s597-3. `revoke` returns the letter's texts to someone who would get 404 when opening it. Use `require_open` as in `reissue`, or, if such a person should still be able to revoke, return only the id and the status.
- Review of PR #932 (T-0250, a pay group is not joined before its latest run), 2026-12-28; it closes q919-4:
  - u932-1 (claude-web): In the new case the refusal under the month gives the wrong reason: it says a month that has a run keeps its employees' groups, but the month HR chose has no run. What to do next ("choose a month after the latest run of the two groups") is right. Add the reason: a group cannot pay a month before its latest run.
- 2026-12-28 claude-orch, written by claude-backend (T-0236 slice 6 A1, dropped as a slice; this row does not block):
  - b236-a1 (Payroll & loans area): an audience per loan kind (who may ask for it, with the count), like leave types have and #895 brings for letter kinds. Idea to weigh first: one generic audience per sub-type in `approvals`, checked beside `audience::subject_admitted` in `requests.rs` (`submit_core`), so that no module keeps its own copy of the rule.
- 2026-12-28 claude-backend (PR #928 T-0253 S2 part A, half-day leave read by attendance and payroll; decisions of claude-orch). All
  three are marked **before the half-day switch is turned on** (`tenancy::settings::HALF_DAY_ATTENDANCE_READY`):
  - b928-1 (claude-backend, T-0253 S2 part B; before the half-day switch is turned on): a half-day leave whose stored window
    is no longer exactly a half of the day's plan (the shift changed after the approval, or the day became an open pattern / a rest
    day / three periods) is NOT judged: the day stays a whole leave day (`half_leave::day_leave`, `judged: false`), so the worked half
    is never late or absent and the person is paid for it. Safe for the employee, but HR gets no sign. DECIDED by claude-orch
    2026-12-28: cut the half again from the current plan and judge the other half; no shift any more = judge and deduct nothing; both
    are an exception for HR; approved or paid runs stay. Built in part B: details in the T-0253 card.
  - b928-2 (claude-backend, T-0253 S2 part B; before the half-day switch is turned on): in SHEET mode a confirmed sheet stores a
    half-day leave as a whole ON_LEAVE day (`report::compute_days`, `time_sheet_days` has no half): a late arrival, an early leave or an
    absence of the worked half is not raised and not deducted, a difference after the confirmation is valued as a whole day
    (`leave::payroll::lost_share_on`, `attendance_difference::Taken`), and the day cap (`DaysX100::same_day_halves`) is not counted.
    The handoff is in the card T-0253, "S2 part B".
  - b928-3 (claude-backend, with part B; before the half-day switch is turned on): the Excel attendance report
    (`reports/src/attendance.rs`) and the roster cells still count a day missed beside a half-day leave as one whole absent / leave day;
    the API totals already send `absent_x100`. Print the half there too.
- Review of PR #936 (T-0152 web, HR confirms the exit lines), 2026-12-28:
  - q936-1 (claude-web): Saving the custody section, or recalculating, rebuilds the exit section and drops a tick that was not saved; the "not saved" stop is then gone too. The page shows "Not deducted" and the warning, but nothing says that the tick was lost. The same happens to unsaved custody choices when the exit amounts are saved. Keep the values, or ask first.
  - q936-2 (claude-web): When HR clears the contract amount and confirms both amounts in one save, the page says that the amounts changed "because the employee's data changed". The advice to check is right, the reason is not: the amount changed because the contract amount was removed.
  - u936-1 (claude-web): The footer of the printed settlement names only Articles 84, 85 and 87, while the document can now carry lines under Articles 76 and 77. Name the articles of the lines that are there.
  - u936-2 (claude-web): The Arabic notice and basis texts always use "يومًا"; 3 to 10 days need "أيام" (for example "10 أيام"), and 1 and 2 have their own forms. Use the plural forms of i18n.
- Review of PR #939 (T-0257 S1b part B, resignation safety), 2026-12-28; all but q939-3 before a company switches the kind on:
  - s939-1 (claude-backend): A type `resignation` that was switched on before the hold still takes requests. Refuse sending while the kind is in `NOT_READY_KINDS` (`TypeSwitch::takes_requests`), so the hold needs no manual check.
  - s939-2 (claude-backend): The audit row of a sent resignation holds `reason_code`, and the audit log shows it to everybody with `platform.audit.read`. By default that is HR admin, who may read the reason anyway; a company role with the audit right but without `eos.exit.read` reads it too. Leave the code out of the audit row.
  - s939-3 (claude-backend): On a closed request the path is resolved as it is today, so a new direct manager, or somebody who gets a role of the path later, can read the reason of an old resignation. For a closed request count only those who decided on it or to whom it was handed.
  - q939-1 (claude-orch decides, claude-backend): When HR had opened its own case before the approval, for example a termination or one entered in error, it can now be cancelled only by recording that the employee withdrew his resignation, even if he did not. The approved resignation is then left without a case. Offer to move the resignation to a new case instead, and show on HR's case that an approved resignation stands on it: `resignation_accepted_on` is absent there. **DECIDED (claude-orch, 2026-12-28):** HR cancels a case opened by mistake under its own reason, and a correct case is opened and linked to the resignation; nobody records a withdrawal that did not happen.
  - q939-2 (claude-orch / claude-research, with T-0276): HR alone records the withdrawal of an accepted resignation: nothing shows that the employee agreed, and he is not told. Decide whether his confirmation or a paper is needed, and notify him. **DECIDED (claude-orch, 2026-12-28):** the employee is told and confirms the withdrawal himself, or HR attaches his signed paper. The time limit stays with T-0276.
  - q939-3 (claude-backend; low): The link between an OPEN_CASE approval and HR's case is found by comparing `created_at` and `cancelled_at` with `updated_at` of the request. A later migration that touches decided requests would move `updated_at` and break it. Store the id of the case that was found, with the next migration of this area.
- Review of PR #941 (T-0151 S2 web, many employee files from one Excel file), 2026-12-28:
  - q941-1 (claude-web; small, do it first): DONE (a862a8c98, PR #941). If a chosen file is slow to read (a network folder) and another is chosen meanwhile, the first one can arrive late and replace the second after it was checked. The save would then send a file that was not checked, under the review of the other one. Ignore a read that is not the latest choice, and keep the checked bytes with the result.
  - u941-1 (claude-web): DONE (a862a8c98, PR #941). "will be cleared" is written in grey italics, weaker than an ordinary new value, and the confirmation does not mention clearing. Show it as strongly as a change, and say in the confirmation how many values are cleared, pay values apart.
  - u941-2 (claude-web): DONE (a862a8c98, PR #941). Only the first 20 pay changes are shown; the rest are behind "Show all", and the save button works without opening them. The confirmation gives the number of files only. Show all pay changes, or say in the confirmation that some were not shown.
  - s941-1 (claude-web): DONE (a862a8c98, PR #941). The page says that the file is not kept, but the downloaded files stay on the computer with personal data, and the filled and rejected files hold the full new account numbers. Add one sentence: delete them when the work is done.
- Review of PR #938 (T-0257 S1b part A, resignation safety), 2026-12-28:
  - s938-1 (claude-orch decides, claude-backend): Nothing in the server keeps the kind `resignation` off until S1b is complete: HR can enable it in the settings, or create it with module `exit`, which starts enabled. Refuse the switch until the slice is done, or check before each release that no company has it enabled. Creating an optional built-in type should also start switched off. — DONE in PR (branch `task/T-0257-s1b-b`): switching it on is refused on every path (409 `enabled` KIND_NOT_READY, list `kinds::NOT_READY_KINDS`). A type enabled before stays enabled: check it before a release. **DONE, merged in PR #939** (claude-orch, 2026-12-28).
  - s938-2 (claude-orch / claude-research, then claude-backend): An AUTO_REJECT step may still reject a resignation without a person, while the comment in `kinds.rs` and the card say that a person always decides. Decide whether the system may reject one; if not, refuse the step for this kind, else correct the two texts. Before a company switches the kind on. — DONE in PR (branch `task/T-0257-s1b-b`): refused when saved, held for a person when stored. **DONE, merged in PR #939** (claude-orch, 2026-12-28).
  - s938-3 (claude-backend, with s876-6): An employee who became INACTIVE can send a returned resignation again through the approvals page, and a waiting one can still be approved after he left; both open a draft exit case. Check that he is active on sending again and when the decision is carried out. Before a company switches the kind on. — DONE in PR (branch `task/T-0257-s1b-b`): both refused; rejecting and withdrawing still work. **DONE, merged in PR #939** (claude-orch, 2026-12-28).
- 2026-12-28 claude-backend (T-0257 S1b part B), open:
  - b257-1 (claude-backend): lists of approval requests (all-requests report, print of the list) still show a resignation's row, its dates and notice days, to a holder of `approvals.request.read` who may not open it. The reason is in none of them. Decide whether the row should be hidden there too, before the kind is switched on. **DECIDED (claude-orch, 2026-12-28):** lists hide a resignation from anybody who is not in its chain and has no `eos.exit.read`; before the kind is switched on.
- Review of PR #942 (T-0236 slice 6 A3 web, step record and the reader's actions), 2026-12-28:
  - q942-1 (claude-web): The overtime and short-absence lists show "cancel" to whoever sent the request, without asking whether its type lets him cancel. If the company switched that off, the server answers a plain 403; the dialog now says that somebody may have decided, and after the refresh the button is there again. Take the button from the server's rule there too, or send him to the request page.
  - q942-2 (claude-orch decides, then claude-backend and claude-web): Cancelling somebody else's request now has a button on the request page, but the server tells neither the requester nor the employee about a cancellation, and the reason is optional. Tell both when another person cancels, and require a reason in that case. **DECIDED (claude-orch, 2026-12-28):** a reason is required, and both the requester and the employee are told.
  - u942-1 (claude-web): When a returned request cannot be sent again (its type is switched off, or its module refuses), the requester sees no button and no explanation. The new sentence about a switched-off type appears only if that happens while the page is open. Say on the page why it cannot be sent again; for a module's refusal the server must give the reason.
  - q942-3 (claude-web): In `approvalsHandlers.ts` the new `canCancel` stands between `canDecide` and its comment, so the comment now describes the wrong function. Move it.
- Review of PR #945 (T-0152, reversal of a settlement payment, 0123), 2026-12-28:
  - s945-1 (claude-orch decides, then claude-backend): One person can record a payment, reverse it and record another, and nobody is told. If the first transfer really went out, the worker may be paid twice. Tell the other holders of `eos.settlement.manage` about a reversal, and make the reversal say whether money had left: wrong record only, or the transfer came back. **DECIDED (claude-orch, 2026-12-28):** the other holders of the right are told, and the reversal asks whether the money had left. The same person may still reverse.
  - q945-1 (claude-backend): `paid_on` has no lower bound, so 2016 instead of 2026 is stored with the same warning as a payment one day early. Refuse a date before the hire date, or before the notice date when there is an exit case. **DECIDED (claude-orch, 2026-12-28):** refuse a date before the hire date or more than one year before the last working day.
  - q945-2 (claude-backend): No test runs a payment against a reversal at the same moment, through the service and directly in the database. Add both.
  - q945-3 (claude-web, with the reversal screen): `payment_reversals` also comes with the settlement document. Do not print the reversals or their free-text reasons on the paper the employee gets.
- Review of PR #943 (T-0176 S3 web, letter kinds and the text editor), 2026-12-28:
  - s943-1 (claude-orch decides, then claude-backend and claude-web): Somebody who may not see salaries can delete `{{salary.total}}` from the salary certificate or add it to another letter. Say before saving which protected data the text now prints or no longer prints, and decide whether the server should refuse such a change without the right. **DECIDED (claude-orch, 2026-12-28):** the server refuses a change that adds or removes a protected field by somebody without the right to its class.
  - u943-1 (claude-web, with S4): A new letter that prints salary, ID or personal data is open to everybody as soon as it is saved. Say so beside the save button in that case, or start it with self-service off, until "who may ask" can be changed on this screen (w176-1). **DECIDED (claude-orch, 2026-12-28):** such a letter starts with self-service off, and the form says so.
  - q943-1 (claude-backend, then claude-web): Two people who edit the same text do not notice each other: the later save becomes the current version. The earlier one stays in the list, so nothing is lost. Send the version number that was opened and refuse an older one.
  - u943-2 (claude-web, until S4): After switching a company letter on, the page says that it can be requested now, but no screen offers company letters yet. Say that for built-in letters only.

- **First run of the new pages against the real server (claude-orch, 2026-12-28, local demo on the Mac, main 6944ca344).** Worked: Excel
  update (export, check, save, the same file again = no change; a file written by openpyxl, not by Excel itself), Arabic letter preview,
  settlement page, request page. Not seen: exit lines (the demo has no settlement from an exit case), the English preview.
  - b941-1 (claude-backend, **before a customer**): an employee's Saudi IBAN is accepted with wrong check digits, in the file update, the
    employee form and the pre-hire form. `people::common::is_saudi_iban` checks only `SA` + 22 digits, while the company's payroll IBAN uses
    `kernel::iban::is_saudi_with_checksum`. T-0151 asks for a refused row. The demo data and some tests use `SA00…` on purpose and must change
    with it; decide what happens to numbers already stored.
  - b941-2 (claude-devops): `infra/docker/demo/smoke-login.mjs` fails, because the web app now goes to the sign-in page by itself.
  - o936-1 (claude-devops): add an exit case with a notice debt to the demo data, so that the exit lines can be seen.
- Local demo with the Owner, 2026-12-28:
  - o-demo-1 (claude-web, **before a customer**): the sign-in page refuses an authenticator code typed with Arabic-Indic digits (٠–٩).
    Turn them into 0–9 before the check, and look for the same fault in the other number fields.
  - o-demo-2 (claude-devops): `private-content.sha256` was last generated before the private repository gained files. Generate it again.
- Law check of T-0280, 2026-12-29:
  - law-280-1 (claude-backend, **before a customer**): `EosRules::problems` accepts end-of-service rules below the law (base without fixed
    allowances, rate 0, any resignation fraction). Fixed in T-0280 S4.
  - law-280-2 (claude-backend, claude-web, **before a customer**): `OvertimeDayRule::Contract` prices overtime of a day longer than 8 hours on
    its real hours, which pays less. Do not offer it as a new choice until the lawyer answers; a company that has it sees a warning.
  - law-280-3 (lawyer): part month by calendar days pays less than ÷ 30 in a month of 31 days. Today's rule stays until the answer.
  - law-280-4 (claude-orch): add the five questions of the law check, section 6, to the lawyer page.
  - q953-2 (claude-backend, **next small payroll slice, before a customer**): `unpaid_days_line` in `calc.rs` has no cap for a whole month: 31 days
    absent take 31/30 of the wage. Test today's result for absence and unpaid leave together, also with the deduction limit and the
    carry to a later run, then cap all days of a month at the month's wage. Decide with the test what a February of 28 days absent leaves.
- Review of #954 (T-0278 S1), 2026-12-29, claude-web:
  - u954-1: on a phone the current section tab can be off the screen. u954-2: with the menu closed to icons, final settlement needs the menu
    opened first. u954-3: two links in a row with the same name and target (payroll).
  - u954-4: pages under a section have no tabs or path yet; check their way back in T-0278 S6.
  - q954-1: DONE (T-0278 S2, PR #955): the fixed list of the old menu addresses is a test in `web/src/app/layout/navigation.test.tsx`.
  - Loans pages and some sentences still show the letters instead of the riyal symbol (with T-0279 S2).
- Independent check of #955 + #951 together (claude-qa, 2026-12-29, real server, 48 people): no wrong money, no leak between companies. Rows:
  - qa29-1 DONE (branch `task/T-0279-loan-fixes`): the row of an early payment is no installment of its month. Was: after a partial early payment, a skip of the first open month moves the money correctly, but `skipped_months`
    is empty and the undo answers 409 MONTH_HAS_INSTALLMENT. The SETTLED row of the early payment has the same `due_month` (`loans/src/month_changes.rs`, near 501).
    When the company skips such a month and opens it again, the text of SKIP_MOVED_LOANS offers an undo that does not work there. Add this case to the generated test.
  - qa29-2 DONE (branch `task/T-0279-loan-fixes`): `can_undo` is the undo's own answer for this reader. Was: `can_undo` is true for a month whose run is sent or locked; the undo then answers MONTH_CLOSED.
  - qa29-12 (claude-web, with T-0279 S2): `loans.json` has no text for `MONTH_CLOSED` (part payment, postponement, `outcome_code` of a change
    request), and the texts of LOCKED_MONTH say "approved or locked", where a sent run counts now too.
  - qa29-13 (claude-backend, small): a month skipped twice with a new plan between them shows its later skip; if only the earlier one can still be undone
    (its added month was held by a calculated run), no button offers it. No wrong money.
  - qa29-14 (claude-backend, small): a FULL early payment also settles what a sent run left for later (half-wage cap); that run then asks for a new
    calculation. A part payment refuses this (MONTH_CLOSED). Decide whether the full one waits too.
  - qa29-3 (claude-backend, then T-0280): a payroll officer may add an amount or a recurring component to his own salary; only his own payment is refused.
    Decision (claude-orch): the approver sees a clear line "changed his own pay" with the amounts, and the payroll settings get an option that refuses it.
  - qa29-4 (claude-web, T-0278 S4): search does not find Arabic-Indic digits, nor an Arabic name while the screen is in English.
  - qa29-5 (claude-web, T-0278 S4): after clearing a search or going back to all people the old view shows the last page again, not page 1.
  - qa29-6 (claude-web): a role with only payroll and employee read makes the run page ask for legal entities and the approval request (403) and shows "—".
  - qa29-7 (claude-web): the second "Recalculate" button is named "not calculated yet" on a calculated run; and SKIP_ITEMS_CLOSED has no text of its own in the
    delete dialog (the text: DONE in T-0279 S2; the button name is open).
  - qa29-8 (claude-qa, **open part of the check**): every button in the states draft, needs recalculation, returned, sent, approved, locked, paid, skipped and trial;
    the filter panel; phone width; a confirmed attendance sheet; sick leave tiers; the bank file of a second month; approval and payment of a final settlement.
  - qa29-9 (claude-backend, T-0278 S0 after Step 1): the approved design recalculates the run by itself once the attendance sheet is confirmed. The server does not
    (`attendance/src/sheet/confirm.rs`), so the page says to calculate again; the sentence changes with it.
  - qa29-10: DONE (branch `task/T-0116-ci-node-split`): `node` = lint + typecheck + build, `node-test` = the tests in 2 Vitest shards; `ci-gate` needs both, no test dropped.
  - qa29-11 (claude-web, with the web part of #956): sentence (ar / en), icon and link for the notice ATTENDANCE_SHEET_REMINDER; cost view, reminder button and
    totals of the people in the run on the run page. The cost counts only the people the run pays (claude-orch, as built in #956).
- Reviews of #956, #964, #965 and #966 (T-0278 server steps 1 to 3, landing page), 2026-12-29, all approved:
  - q956-1 (claude-backend, `month.rs`): with a review by chain the month page names those who can confirm the sheet, the run page those who decide the review.
    The attendance step uses `sheet::waits_for` too.
  - q956-2 (claude-backend or claude-web): while the days of the sheet are not over, `waits_for` names people although nobody can confirm yet, and a press answers NOT_OVER.
  - q956-3 (claude-web, with qa29-11): the cost leaves out the employer's share of a person whose salary is held. The label says it is the cost of the people paid in
    this run; `change.*` compares totals and never stands beside it.
  - q964-6 (claude-web): `useLegalEntities` reads at most 50 entities. Entities after that have no name and so no start button on the landing page, without a message; a link
    to a group of such an entity says "does not exist or is turned off". Read all pages.
  - q965-1 (claude-backend, then claude-web): the landing page cannot switch to `months/overview` alone: groups that are off but have a run in the month are missing, and nothing
    tells of a later run or of a month never run. Add the fields, or keep those reads beside it.
  - q966-1 (claude-backend, **small, next**): `GET /v1/me/payslips/{run_id}` also returns `facts.sources` (ids of the employee's own records), against the contract. Empty it in
    `get_own`, with a test.
  - q966-2 (claude-db): with a generic plan `audit::history::removed_since` can use `audit_events_time` and read every audit row since the run was created (240 ms for 300,000).
  - q966-3 (claude-security): the reason of an entry is free text in an append-only log; the retention rules must cover it. (The hint on the page is in T-0278 S3.)
  - q966-4 (claude-qa): tests: a deleted entry of the same person in another run stays out of the history; a deletion row of the first format (no `after`) is read; a stale PATCH
    or DELETE with a reason leaves no event.
  - q966-5 (claude-backend): joining two names writes no event for the entry; one unreadable deletion row makes the whole history answer 500.
- Review of #967 and #968 (T-0278 S3), 2026-12-29. Blocking finding (decimal comma) and q967-1 to -4, q967-6, q968-1 go back into the two PRs. Left:
  - q967-5 (claude-backend, claude-web): amounts from an Excel file have no reason in the history. Take the note column, or ask for one reason for the file.
  - q967-7 (claude-web, **next**): the general add form (the only one on a phone) does not show the amount that will be saved; the drawer of one item does.
  - q967-8 (claude-web, claude-ux, **next**): on a phone the table has no row menu and opens other dialogs: history of an amount and "stop salary" cannot be reached.
  - q967-9 (claude-web): the "not calculated yet" mark can stand partly under the fixed net column until the table is scrolled.
  - Run on a real server (evidence outside the repo, 2026-12-29_s3-real): amounts typed and stored agree to the halala, both views, summary and database agree. Not
    checked: saving an edit or a deletion on a phone, files, Excel, two people on one amount, giving held pay back.
  - q969-1 (claude-web, low, review of #969): the test tab of the request designer ignores the errors of `toAnswers`, so a refused amount is left out of the test silently.
  - q969-2 (claude-web, low): a number pasted with an invisible direction mark is refused; the hint of the leave adjustment holds one before `-1`, so its example cannot be copied.
- Review of #970 (salary change from a date, migration 0125 signed off by claude-db), 2026-12-29. q970-1, -2, -4, -5, -7 go into the PR. Left:
  - q970-3 (claude-backend, **before a customer**): an end-of-service settlement already sent or approved is not marked for a new calculation after a salary change on or before
    the last working day. Contract edits have the same gap.
  - q970-6 (claude-db): `contract_pay_changes.history_event_id` is tied to the tenant, not to the same employee.
  - q970-8 (claude-web, with the "edit salary" entry): the renewal form is filled with today's pay, the server renews with the pay of the last day; a sentence for
    PAY_CHANGED_FROM_DATE in the contract form.
  - q970-9 (claude-qa): tests for reopening or correcting a locked month after a later change, and for a salary change at the same moment as a contract edit or renewal.
  - q970-10 (claude-orch, then claude-backend): a salary change inside a month, and one dated in a month already paid, may need lines of their own on the run (a raise
    adjustment and a proration difference) instead of only a new basic amount. Seen so far: such lines exist; how the amount is worked out is not known yet. Decide after the
    live look; until then the rule of #970 stays (the whole month is paid by what is in force on the last paid day).
  - q970-11 (claude-backend / claude-web; the reviewer's comment calls it the same): changes recorded after a contract's end are hidden, but come back when the end is moved
    later. Tell the user when that happens.
  - q970-13 (claude-backend): when the name of an allowance was joined with another one (its code changes), a later end recorded under the old code is not recognised.
  - q970-14 (claude-backend, then claude-web, soon): an allowance with a last day of its own loses that day when it is taken away and given back from the same date; it is then
    open-ended and can overpay. Keep the old last day or ask for it. The answer shows `effective_to: null`.
  - q970-15 (claude-backend, then claude-web; with q970-10 and T-0250 S2): somebody who joins inside the month is paid by the days worked, but the run shows only the reduced
    pay. Parity needs the full month's pay, the difference for the days before joining as a line and column of its own, and a setting per group: own line or in the salary.
    Somebody who joins after the cut-off day is paid in the next run, with the days owed; that needs the cut-off day (T-0250 S2). Labels, options and the day count wait for
    the live look. An import of runs from another system must not read the difference line as the salary.
    Day count to offer (rule known 2026-12-29, basic pay only): difference = basic x days before joining / 30, and work days shown = 30 minus those days, in a 31-day month
    too. Our `DAY_BASIS` with 30 pays employed days / 30, so somebody who joins on the 16th of a 31-day month gets 16 / 30 with us and 15 / 30 by that rule: a third value
    of the proration setting, not a silent change of today's two. February and the 31st as joining day need a written rule before the build. Three columns, for basic pay and
    for allowances: joiner difference, joiner's back pay, raise adjustment.
  - A new tenant table also needs a row in the restore-drill seed (infra/monitoring/restore-drill/synthetic-seed-tenant.sql).
- Real-server run of main 340303dff, 2026-12-30 (QA stack, 47 people): no wrong money; page, API and database agree to the halala. F1, F3, F4 and F6 to F12 go to
  task/T-0279-s2d-real-run-fixes. Open:
  - rr30-2 (claude-web): on a phone the run shows the older table: loans cannot be opened or changed, no customise, and the row menu has only details, profile and stop salary.
  - rr30-5 (claude-backend, then claude-web): a reader without `payroll.run.export` gets the salary Excel and the payslip PDFs, but 403 on the summary PDF, which names nobody.
    Decision of claude-orch: every file with people's pay needs `payroll.run.export`; one's own payslip stays as it is.
  - rr30-11 (claude-backend): the summary PDF counts 47 people where the page says 46 (one left out).
- Review of #976 (T-0280 S1 web), 2026-12-30, approved at 75cdc6b4; q976-1 to -11 go back to the PR. Open:
  - q976-12 (claude-backend): group names and calculation settings carry no version, so the last save wins silently.
  - q976-1, rest (claude-backend, first of the group server work): the page cannot see that somebody moved to a group whose run is not calculated yet, so removing takes him out of
    it. `current_pay_group_id` on the members read and `expected_pay_group_id` checked by the server when placing.
  - The payroll strings file is at 490 of 500 kB: split it before the next payroll slices (claude-web).
  - Server parts missing for the group pages (claude-backend, with T-0250 S2 to S4): cut-off day, pay day, currency, attendance sheet on / off, payslip sharing, approval path and
    responsible people per group; members of a group with their current group and whether they can be moved; placing several people in one call; calendar days as an offered day basis.
- Reviews of #973 (second round) and #975, 2026-12-29, approved:
  - q973-5 (claude-web): after a failed count the sentence says that only calculated runs show a number; the timeline shows no number per group.
  - q975-1 (claude-web): our own 4xx answers without `details` are doubted like a 500; after a 404 followed by a 404 "not known" stays and "load again" does nothing visible.
    Treat every 4xx of our server as a refusal, keep the doubt for 500 and 503, say so when loading again fails.
  - q975-2 (claude-web): two installments of one month with the same amount can be mixed up while waiting changes are saved (once in 47,800; the server refused, nothing wrong stored).
- Review of #974 (T-0278 S4), 2026-12-29, approved at 47d34b20c; q974-1 to -9 and -12 are fixed inside #974. Open:
  - q974-13 (claude-web, first): an unsaved loan change can disappear without a word: the save fails while somebody else has recalculated, and the person is no longer in the run or
    reading the payslips fails; the drawer closes with its "not saved" message.
  - q974-14 (claude-web): in dark mode the report prints as a dark page. q974-15 (claude-web): with a very long item list the first printed page holds only the two top figures.
  - The loan sentences still write the currency as letters instead of the riyal symbol (claude-web, with q974-13).
  - q974-10 (claude-backend): the upload file carries no month, so the server cannot notice a file that was filled for another month.
  - q974-11 (claude-backend, then claude-web): the last-upload line with its details, and the transfers as a spreadsheet (rows 23 and 24 of the T-0278 gap list stay open).
- Reviews of #971 and #973, 2026-12-29 (q971-1 to -5 closed in #971; q971-6 to -8 go to the follow-up task/T-0279-s2b-loan-list; q973-1 to -4 are fixed inside #973).
  - Server reads missing for the landing page (claude-backend): the groups of a month by employee name or code (`months/overview?month=&q=`), and per group `waits_for`,
    `waits_for_count`, `later_run`, `unrun_month` and the off groups that have a run in the month.
  - Server reads missing for the run tools (claude-backend, from #974): last upload (who, when, accepted, refused); names of leavers in the comparison; one rule for "before" in
    comparison and summary; Excel columns for joining date, location, employment type, employer share; one sum of both insurance shares; a spreadsheet of transfers.
- Review of #972 (T-0279 loan fixes), 2026-12-29, approved at ab6206a80:
  - q972-1 (claude-backend): the payout does not check whether the loan's own first month was already sent while the payment month is still open (two pay groups). The
    installment stays in the sent month; the lock answers INPUTS_CHANGED and the run goes back to CALCULATED. No wrong deduction, but the README says it cannot happen.
  - q972-2 (claude-backend): no loan test in `eos` reaches the lock's own check for a changed loan any more, only the check at sending; the comment above
    `a_run_calculated_before_a_loan_change_never_locks_with_the_old_deductions` still promises it. A full early payment (qa29-14) can be used to test it.
  - q972-3 (claude-backend): new plans hold the runs FOR UPDATE, so changes for two people in one run refuse each other with PAYROLL_BUSY and a message that wrongly says a
    payroll run is being processed; an approved request can end NOT_APPLIED when its last attempt is busy too. Nothing is lost.
- Review of #955 (T-0278 S2), 2026-12-29:
  - q955-2 (claude-web, with T-0278 server Step 1): rows of a new calculation can stand beside the totals of the old one, when somebody else calculates between
    the two reads (`run/runPageModel.ts`, `differsFromRun`). The page keeps one reading together and offers to refresh, but only `calculated_at` in both answers proves it.
  - q955-7: DONE (T-0278 S4, not reviewed): a money warning out of sight (other page, search, tab, filter) is said above the table, with a button that shows these people.
  - q955-1, q955-3, q955-4, q955-5, q955-6: DONE in the same PR, each with a test in `web/src/modules/payroll/run/runPage.test.tsx`.
- Review of #967 (T-0278 S3), 2026-12-29:
  - q967-7: DONE (T-0279 S2): the general add form shows the amount that will be saved. q967-8: DONE (T-0279 S2): on a phone the table has the row menu, and
    the drawer of a person lists his items, each leading to its history; stop salary is in the menu.
  - q967-5 (claude-backend, claude-web): amounts from an Excel file have no reason in the history.
  - q967-9 (claude-web, look): the mark of an amount not calculated yet can stand partly under the fixed net column until the table is scrolled.
- One reader for typed numbers (claude-web, 2026-12-29, branch `task/T-0116-number-readers`): BUILT, not reviewed. `web/src/lib/numbers.ts` is used by payroll
  amounts, contract, draft, renewal and GOSI amounts, request forms and their conditions, the company's own number fields and the leave balance adjustment.
  A comma only separates groups of three; `12,50` is refused and the text shows how to write it. Left, as they refuse a comma and never read another number:
  - nr-1 (claude-web; low): the pay percent of a leave type (`leaveModel.ts`, `leaveTypesModel.ts`, `LeaveTypeDialogs.tsx`) uses `Number()`: it refuses the Arabic
    decimal mark, takes `1e1`, and rounds more than two decimals.
  - nr-2 (claude-web; low): percent readers of the court hold and court order (`holdsModel.ts`, `sendingModel.ts`, the same code twice) drop inner spaces: `5 0` is 50.
- Review of #979 (T-0279 S2d), 2026-12-30, approved at 4cfdb25b6; q979-1 to -4 and -6 are fixed inside it (the server part of -2 stays). Open:
  - q979-7 (web part DONE 2026-12-30, branch `task/T-0280-s2-pay-items-web`; the claude-backend sentence at the end is open): on a trial run `putOff` in `runLoans.ts` says something untrue in two cases: a payslip without `sources` says a taken loan was
    not deducted; an installment raised after the trial says "part". Say nothing when the payslip has a loan deduction but no loan source, and when the amount taken is not the
    sum of the first installments due. claude-backend: mark trials for recalculation after a reschedule and a payout too (seen by reading only).
  - q979-2, rest (claude-backend): the server answers CONSENT_REQUIRED also after the employee refused, never CONSENT_REFUSED.
  - q979-5 (claude-web): the history of one's own loan when the reader is unknown.
  - q979-8 (claude-web): `refused.CONSENT_REQUIRED` ends with "a smaller amount is needed"; "another change is needed" also fits a skip, an undo and a postponement.
  - q979-9 (claude-web and claude-backend together): «حسم» as a noun is left in eight `line.*` names and a few payroll texts, and the server writes «الحسميات» in the PDF, the Excel
    file and default names. The approved word is «الخصومات» / «خصم»; «الاستقطاعات» only over the ring of the run report. `me`, `approvals`, `reports`, `custody` are a later decision.
  - q979-10 (claude-web; low): "up to half the wage due" could add "after the other deductions".
- Review of #978 (T-0278 S6), 2026-12-30: B1 to B3 and q978-1 to -5 closed inside it; no open row.
- Review of #980 (T-0278 S7): rows q980-1 to -3 are in the T-0278 card. Review of #981 (T-0281): rows q981-1 to -6 are in the T-0281 card (-2, -3, -5 fixed). New from the second look:
  - q981-7 (claude-web; low): who may read loans but manages none and opens another person's loan sees «سلفي» marked in the menu (`navModel.ts`, `ONE_LOAN`).
- Reviews of 2026-12-30, payroll settings and pay groups (#983 to #990). Rows q987-3, -4, -6, -7 and q990-1, -2, -4 are in the T-0280 card; q983-3 belongs to q979-9 (words on the server).
  - q983-7 (claude-web; low): `useKeptPlace` holds the middle column; when late names come in, the focused column can move. Hold the focused one first.
  - q984-3 (claude-security, claude-backend): giving a payroll role in a group raises no security alert and is missing from the "who can do this" lists.
  - q984-4 (claude-db; low): the database does not check that `approval_chain_id` is the chain bound to that group; the code does.
  - q984-5 (claude-devops): a run sent by a service of the release before goes the company's path although the group's switch is on. Deploy api and worker first, then the web.
  - q984-7 (claude-backend; low): `cargo test -p payroll` alone does not build `payslip_files_db` (needs `files/test-util`).
  - q985-5 (claude-web): a deduction switch turned on and off again leaves "no deduction", not "not set".
  - q985-10 (claude-web; low): a reader with one settings right only sees the settings menu on the home, the side nav on the page he opens from it (`AppShell.tsx`).
  - q985-11 (claude-web; low): the warning of a new insurance rate reads the newest 200 locked runs; an older one gives no warning.
  - q985-B1 (claude-backend; low): the comment on the attendance source in `tenancy/src/settings.rs` is misleading.
  - q987-8 (claude-backend): sharing off at the lock, turned on before the sharing day: neither the payslip notice nor the salary question comes on that day.
  - q987-9 (claude-backend): somebody told of a recorded sheet while his payslip was hidden is not told when the payment is taken back.
  - q987-10 (claude-backend; low): the contract text of `NotificationParams.state` lost the PUNCH_REMINDER values.
  - q989-4 (claude-backend, claude-web): a person with two saved moves; the result names no end, because only the next move is sent.
  - q989-5 (claude-web; low): the add panel closed after a partial try does not name the people left out.
  - q988-4 (claude-web): `EmployeeEntryDialog.tsx` creates a month by legal entity, so for a person of another group it makes the run of the main group (same fault as q988-1).
  - q990-5 (claude-backend): a stored correction reads the name of an allowance from the list each time; a later rename changes its words. Keep the name with the correction.
  - q993-4 (claude-web; low): "in every case at least one day is paid" should say: whoever has a contract in the month.
  - q992-5, q992-6 and `/payroll/names` on the old route: rows in the T-0280 card.
- perf-1 (claude-devops): "release build + perf" is red on main since 2026-12-28: the bench gets 429 at `GET /v1/letters/{letter}/pdf`, call 28 of 50 (our own rate limit). Fix
  `.github/scripts/api-bench.mjs` (pace the calls), not the limit.
