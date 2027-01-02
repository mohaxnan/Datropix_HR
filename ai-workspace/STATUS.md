# STATUS — single source of truth for "where are we now"

> Only claude-orch edits this file (after every phase change, assignment change, or Owner decision).
> Every other file links here instead of repeating the current phase.

**Last updated:** 2027-01-02 by claude-orch (merged since 12-30: #994 to #1028, #1031, #1033, migrations 0130 to 0141; see item 0)
**Project location:** `~/dev/Datropix_HR` on the Owner's Mac since 2026-12-27 (before: `C:\dev\Datropix_HR`) (outside any cloud-synced folder). Private companion repo: see PRIVATE-REPO.md.

---

## Current phase

```
Strategy: ADR-0006 (private) — run alongside the pilot's existing HR system.
Rule: ADR-0007 — quality first. NO code until the BLUEPRINT is approved by the Owner.

[NOW]   Phase 0  Groundwork & decisions        — blueprint APPROVED · research in REVIEW · legal/expert questions open (no Phase 1 blocker)
[NOW]   Phase 1  Engineering foundation        ← OPEN: blueprint APPROVED by Owner 2026-12-07
[NOW]   Phase 2  Platform core               ← local build started 2026-12-11 (Owner); deploy waits for Phase 1 gate
[WAIT]  Phase 3  Connectors & unified view
[WAIT]  Phase 4  Core HR in shadow mode + comparison reports
[WAIT]  Phase 5  Mobile app
[WAIT]  Phase 6  Cutover at the pilot company
[WAIT]  Phase 7  Expansion (other companies · gov · QR forms · AI assistant)
```

## Waiting on Owner (decisions that block work)

| # | Decision | Blocks | Where |
|---|----------|--------|-------|
| ~~1~~ | DECIDED 2026-12-07 (Owner approved all recommendations) — Approve repo layout (location DONE: C:\dev\Datropix_HR) | T-0007 → all Phase 1 | decisions/ADR-0003 |
| ~~2~~ | DECIDED 2026-12-07 (Owner approved all recommendations) — Git host + account (GitHub private recommended) | T-0007, T-0013 | decisions/ADR-0003 |
| ~~3~~ | DECIDED 2026-12-07 (Owner approved all recommendations) — Approve RLS strategy | Phase 2 | decisions/ADR-0002 |
| ~~4~~ | DECIDED 2026-12-07 (Owner approved all recommendations) — Cloud: AWS Saudi (recommended, not live yet — announced Dec 2026) else Azure Saudi East; may staging (synthetic data only) run in AWS UAE meanwhile? | T-0014 | decisions/ADR-0004 + reports/analysis/2026-12-07_cloud-provider.md |
| 5 | Which tools/agents will be used besides Claude Code (if any)? | team/ROSTER.md | — |
| ~~6~~ | DECIDED 2026-12-07 (Owner approved all recommendations) — Approve ADR-0005 (API rules) + Phase 2/3 scope additions from Jisr map | Phase 2 | decisions/ADR-0005 |
| 7 | Recruitment/ATS module — in scope or not? | roadmap | IDEAS.md I-004 |
| ~~10~~ | DECIDED 2026-12-07 (Owner approved all recommendations) — Browser-runner tech: Playwright TS sidecar (recommended) vs pure Rust | T-0008 | decisions/ADR-0011 |
| ~~11~~ | DECIDED 2026-12-07 (Owner approved all recommendations) — Approve Postgres job queue (no Redis/SQS at start) | Phase 2 jobs | decisions/ADR-0010 |
| ~~12~~ | DECIDED 2026-12-07 (Owner approved all recommendations) — Design preferences: color, dark mode, font, digits (defaults exist) | web skeleton T-0011 | architecture/design-system.md §6 |
| ~~13~~ | DECIDED 2026-12-07 blueprint APPROVED — Approve the BLUEPRINT as a whole (architecture/ + specs/) | ALL of Phase 1 | architecture/README.md |
| ~~14~~ | DECIDED 2026-12-07 ACCEPTED — ADR-0013 field-level encryption (recommended: accept with blueprint) | Phase 2 PII tables | decisions/ADR-0013 |
| ~~15~~ | DECIDED 2026-12-07 — connector access design (private) | — | private repo |
| ~~16~~ | DONE 2026-12-07 (workflow scope granted, verified) — Run once in a terminal: `gh auth refresh -h github.com -s workflow` (lets agents push CI files) | T-0013 CI | T-0007 report |
| ~~8, 9~~ | DECIDED 2026-12-07 — connector access design (private) | — | private repo |
| 17 | AWS account for staging + production (KSA region) | T-0054, T-0046, T-0070, T-0079 (Phase 1 gate G3/G5/G6) | infra/README.md |
| 18 | Turn on branch protection for `main` (or accept the risk in writing) | Phase 1 gate G2 | T-0016 plan D4 |
| 19 | GitHub secret scanning + push protection; "keep my email private" + "block pushes that expose my email" | — (hardening) | repo settings |
| 20 | Restrict GitHub Environment `staging` to `main` before `STAGING_DEPLOY_ENABLED` | first staging deploy | infra/README.md |
| 21 | Claim the `@datropix` npm scope | supply chain | claude-devops report 2026-12-08 (npm scope) |
| 22 | Old merge commits in public history carry a personal e-mail: accept or rewrite history (also merge commit 7745b8d of #199, 2026-12-10 — merged by an agent session without the noreply identity) | — | private repo |
| 23 | Interviews for the domain model and module specs | T-0019, T-0021 | — |
| 24 | Legal review before any external customer | T-0003 | private repo |
| 25 | Ask GitHub Support to purge an orphaned commit that still opens by its SHA (security detail; low risk — runtime controls cover it). Same request as the old PR #16 comment revision | — | private repo |
| ~~26~~ | DECIDED 2026-12-11 (Owner) — exception to CONSTRAINTS #29: build and test Phase 2 locally while the Phase 1 gate waits only on AWS + Owner actions; no Phase 2 deploy before that gate closes | Phase 2 | PHASE2_PLATFORM_CORE.md |
| ~~27~~ | DECIDED 2026-12-12 (Owner) ACCEPTED — Accept ADR-0002 A2 + ADR-0013 amendment A1 (T-0098, PR #174): pre-tenant global identity tables behind definer functions; 3 platform keys for identity secrets | T-0091, T-0093 merge | decisions/ADR-0002, ADR-0013 |
| ~~28~~ | DECIDED 2026-12-12 (Owner) — G6 backup deletion: option C chosen (Owner 2026-12-12): a deletion ledger (ids only, no PII) in an append-only, Object-Lock KSA bucket outside the DB and its backups, retained ≥ longest backup retention + 30 days (today 395 d), replayed after every restore before traffic. | Privacy center / DSR (wave 2) | decisions/ADR-0013 A1.8 |
| 29 | O1 — separate `app_auth` login role for identity writes (recommended before the first external tenant) | none for v1 | decisions/ADR-0002 A2.6 |
| ~~30~~ | DECIDED 2026-12-12 (Owner) ACCEPTED — Accept ADR-0016 SSO design (T-0097, PR #171; design only) | SSO build (later) | decisions/ADR-0016 |
| ~~31~~ | DECIDED 2026-12-10 (Owner) ACCEPTED — ADR-0017 identity via Keycloak + CONSTRAINTS §4 amendment (Keycloak = non-Rust server #2, self-hosted KSA, pinned ≥ 26.8.2) (O-K4; O-K1–O-K3 and residuals R1–R8 accepted with the ADR) | identity build (T-0091/93/95/99 reduced; T-0102–T-0105) | decisions/ADR-0017 |
| ~~32~~ | DECIDED 2026-12-11 (Owner) SIGNED OFF — PROTOCOL §7 sign-offs: #180 T-0092 (audit), #191 T-0041 part 1 (RLS test suite), #196 T-0094 (permissions); all merged. Also #222 T-0107 (audit of denied role changes), signed off 2026-12-11, merged | — | PRs #180, #191, #196 |
| ~~35~~ | DECIDED 2026-12-15 (Owner) — the reference knowledge is collected and is the basis of the plan; the agents build the full work through ai-workspace. The build freeze of 2026-12-13 ends. One slice at a time: the Owner tries a slice before the next one of the same area starts | — | private repo |
| 33 | External penetration test before the first external customer: choose vendor + sign the test authorization (T-0114 prepares scope, accounts, rules) | first external customer | tasks T-0114 |
| 36 | Is the attendance month closed at month end and paid after it? (recommended: yes) | T-0149 part 3 | spec of T-0149 |
| 37 | May HR recover a difference found after payment from a later salary? (recommended: yes, one by one, after telling the employee and a legal check) | T-0149 part 3 | spec of T-0149 |
| 38 | Who approves payroll; may an HR officer change a salary; one approval for several paydays; who may be paid in cash | T-0181 B2, T-0150 | phases/ROADMAP_CORE_HR.md |
| 39 | May the employee see the file attached to his own deduction? (today no; recommended: no) | T-0111 F3 text | card T-0111 |
| 40 | Four capabilities that need an outside provider or move money — build any of them? (a) online travel booking and payment through a travel provider; (b) a travel credit line from a vendor; (c) a government payments hub (government bills and service fees paid from the product); (d) market salary benchmarking from an outside data source. Recommended default for each: **not now** (no card is written; the in-house parts are T-0270 trips without booking and T-0273 salary bands without market data) | nothing today; would open new cards | cards T-0270, T-0273 (Out lines) |
| ~~34~~ | DECIDED 2026-12-11 (Owner) — fewer review loops: one reviewer, one round; only isolation / auth bypass / data loss / broken build block; the rest goes to the hardening backlog (T-0116); deep security testing at phase end + external pentest (PROTOCOL §7 fast lane) | — | PROTOCOL §7 |

## Where the work stands (2026-12-28)

Weekly usage limit: the Owner asked to go on after the first stop, so a second round was built; no new slices since 62 %. Work resumes after the reset on **2027-01-02, 08:00 Riyadh**.
main has migrations **0001–0124** without gaps.

**Merged on 2026-12-28 (evening of the reset week):**
| Area | PRs |
|---|---|
| Requests and approvals | #914 path conditions by group, unit and manager · #921 reminder and "decided in place of" marks (0120) · #942 step record and buttons by the server's flags (web) · #938 + #939 a person decides every resignation, who sees the reason, acceptance date; the server refuses to switch the kind on (T-0257 S1b) |
| Payroll and exit | #919 calculation settings screens · #932 placement that would block a pay group is refused · #876 resignation request (0115) · #917 final settlement: notice, Art. 77, payment record (0118) · #925 exit plans screen · #936 HR confirms the exit lines (web) · #945 reverse a wrong payment record (0123, server) |
| Attendance and leave | #905 + #923 requests closed by a roster change · #879 attendance sheet review by approval (0116) · #877 flexible start (0117) · #920 + #924 punch reminders and mutes (0119) · #928 half-day leave in attendance and payroll, switch still off (T-0253 S2 part A) |
| Letters | #895 own letter kinds, wording versions, Hijri dates, preview (0121) · #916 letters requested by kind, issued with version and number (0122). Rollout: start the new worker before the new api (row q916-5) · #943 letter kinds and template editor (web, T-0176 S3) |
| Employee file and tasks | #890 update many files from one Excel file (server) · #941 its page (web) · #929 stale task message |

**Open pull requests:** none.

**First work after the reset, in this order:**
First of all, check item 1 (CI on main).

0. **Payroll to full parity: T-0278, T-0279, T-0280, T-0281, before everything below.** The Owner approved the run, the loans and the payroll settings, and said on
   2026-12-30 that the run with the loans inside it is the measure for the rest. The new design belongs only to the payroll screens agreed with him; the side menu (T-0281) is the
   one part that changed everywhere. His standing order of 2026-12-30: whatever exists in the live reference is approved; we find the gaps ourselves, page by page.
   Weekly limit this week 85 %, orderly stop from 83 %. Merged on 2026-12-30: all columns of the run (#983), approvers and managers of a pay group (#984), payroll settings
   home and pay components (#985), roles in a pay group (#988, with #986), data, people and sharing of a pay group (#987 server, #989 web), pay items as data (#990, server).
   Also merged that day: screen of the pay items (#992), details of the run table (#993). Closed on the Owner's word on 2026-12-30 in the evening.
   **Way of working from 2027-01-02:** one page of the reference at a time, copied whole (screen and server together, every form, menu and rule), then a side-by-side table and a
   real-server save; only then the next page, and only then "ready". First read everything claude-jisr has delivered (private repo) and account for each point as built or not.
   **State on 2027-01-02, 04:30 (the week's balance was used up on the Owner's word; work goes on after the reset at 08:00):**
   - **Merged since 12-30:** all of #994 to #1028, #1031 and #1033; migrations to 0141. Run columns, loan types, paying a loan out in the run, formulas, ticket and trip policies, allowances,
     end of service, settlements, deductions per pay group, loan policy per legal entity, how an addition is paid (server), base of overtime and penalties, group switches on the
     attendance sheet, run table part 1, pay group settings.
   - **Merged in the night as one joined tree, #1031 (main ffe10686d), all checks green:** #1022 (0141), #1023, #1027, #1024, #1028, #1031, #1033: pay items pages, a switch per pay group for
     an addition or deduction, run table part 2, notes of a run, printed papers (server).
   - **Then, in this order:**
     1. #1030 loans in the employee's file, server (0142 signed, approved at 486da1ed4, **never compiled**), then #1029 its web (q1029-1, a payment recorded twice after a lost answer, is fixed in dd52fe3f0 and needs its re-check; the web on main still has that fault until #1029 lands).
     2. #1035 server gaps of the pay items page (approved at b889d5f64, rows in 706708754, never compiled), then #1036 its web (approved at f6e203676; rows q1036-2 to -4 and s3m-1).
     3. #1032 exemption from deductions only, T-0284 (0143 signed, approved, never compiled), then its web (branch `task/T-0284-exempt-deductions-web`).
     4. #1037 run table part 3 (blocker B1, the 0.00 of a loan paid out, is fixed in 3d20849a9 and needs its re-check, the full suite and CI), then part 4 (notes, printing, bank filter; draft on `task/T-0280-s5-run-table-web-4`, tests not written).
     5. Not started: full overtime editor, paying tickets and trips in the run, expense claims, a loan that is forgiven, the server's own guard against a repeated payment.
   - One build at a time; a shared CARGO_TARGET_DIR saves a full build, but touch the sources when another worktree built it. The disk is the limit (about 10 GB free).
   - **Page 1, pay components:** the comparison of all five tabs with the reference is written (private, orch's evidence folder). The page is not "ready" before its rows are in.
   - For claude-jisr: an open ticket policy and an open trip policy with their answers; the add pages on the screen; which field the insurance filter of a trip policy is (q1014-8); the insurance settings page with data.
   - **Deploy conditions** (T-0280 card has them in full). API before web. Only after the last api AND worker of the release before are gone: an addition paid outside the run (0138), the first own base of
     overtime or penalties (0139), the first group switch turned ON (0140), the first exemption from deductions only (0143), the two ready deductions (#1035). Before the release of 0140 lock the runs
     that are sent; an open month whose sheet was confirmed before it is confirmed again before group switches are used. Guarantors (0142): a way to correct and erase them, and a retention period, before real data.
   Demo: see the last line of this item for the version in it.
   Demo at the time of writing: main at ffe10686d (#1031), migration 0141, checked on 2027-01-02 on the real server: pages opened (85 of 86, the known 404 of `/me/schedule`), totals of
   three runs unchanged, an addition paid outside the run leaves the net alone, a pay group's switch leaves the company and the other group alone, a run note is added, changed and deleted.
   Scope = the acceptance list named in the cards. A slice gets a run against the real server before the Owner sees it in the demo. Items 1–8 follow, or run beside it only where
   they do not touch the payroll or loan files.
1. Check that CI on main passed in full on its last commit.
2. One run against the real server, with pictures, of the pages that were only seen on mocks: exit lines (#936), Excel update with a
   file saved by Excel itself (#941), step record (#942), letter kinds with a real Arabic and English preview (#943). No customer
   uses them before that.
3. T-0152 web: reversal of a payment, texts for the two new warnings (they show as bare codes until then), the seen amounts. With
   rows s945-1, q945-1, q945-3.
4. T-0253 S2 part B (next free migration): half-day leave in sheet mode, then the switch. The decisions are in the card; the rows marked
   "before the half-day switch is turned on" come first.
5. T-0176: audience picker (w176-1) with S4 (request dialog), s943-1 and u943-1; q916-6 (server) before the numbering page.
6. Resignation: rows s939-1..3, q939-1, q939-2, b257-1, the screens and T-0276. Then lift `NOT_READY_KINDS`. The kind stays off until then.
7. T-0151 S3: completeness per employee and the filter "what is missing" (server, then web).
8. Row q942-2: cancelling somebody else's request. T-0265 mobile part.

**Migration numbers:** merged to 0141 · given and signed: 0142 (#1030), 0143 (#1032) · next free 0144 (T-0264 S5 and T-0253 S2 part B take a number when they are close to merging). A number never goes to a slice nobody has started.

Building follows `phases/ROADMAP_CORE_HR.md`. Owner questions #36 and #37 are still open.

## Active work

| Card | Who | State |
|------|-----|-------|
| T-0016 Phase 1 gate — stage 3 (#162) | claude-qa | DONE: every locally runnable gate PASS; gate waits only on AWS (#17) and Owner actions #18, #19, #22 + NDA lawyer review |
| T-0019 domain model · T-0021 module specs | claude-orch | waiting on Owner interviews (#23) |
| T-0017 reference map (private) | claude-jisr | REVIEW |
| T-0003 third-party API terms (private) | claude-research | BLOCKED (no web access in session) |

## Open issues (P1)

_None open in code._ Deploy pipeline code is complete (build → dry-run → deploy, migration-set hash guard,
bootstrap-migrate image pinned by digest in ECR); it has not run against AWS yet (#17).

## Recent changes
- 2026-12-28 — Project runs on the Mac. See "Where the work stands" above for the merges of the day. Migration numbers were reassigned so that ready work does not wait for unbuilt slices.
- 2026-12-22/23 — Merged #593 (0071, T-0240 groups slice 2), #607 (0072, T-0242 S1), #617 (T-0242 W1), #605 (T-0244 S1 web), #592 (0073, T-0178 S1 → done). T-0242 Owner questions O1–O3 decided by claude-orch under the 2026-12-11 delegation (no map; web punch per policy, off by default; positions 180 days default and max) + A2 (notice version bump on `keep_outside_position`).
- 2026-12-16 — Night run. Merged: T-0168 (#403, #406), T-0169 (#399), T-0171 (#401), T-0182 (#405), T-0183 (#411), T-0184 (#417), T-0185 (#418, #421), T-0186 backend (#420), T-0187 (#425), T-0188 backend (#423), T-0111 F0–F2 (#404, #408, #414, #416), T-0149 parts 1, 2a, 4a (#407, #410, #413). Demo updated twice and walked three times in a real browser (reports/reviews/2026-12-16_claude-qa_demo-walk*.md). Approve + lock and the handover sheet passed in the first walk but were not walked again after the update. Never tested: bank file, printing on paper, a real phone.
- 2026-12-15 — Roadmap for core HR written (`phases/ROADMAP_CORE_HR.md`) with 15 new cards: payroll first, every slice ends in something the Owner can use. T-0168 and T-0169 in build.
- 2026-12-15 — T-0164, T-0165, T-0166 merged (#395, #396, #397): payroll never locks with changed loan deductions, clear messages for it, an approved loan change always ends in a visible state. Known gap: b166-1 (T-0116).
- 2026-12-12 — Owner direction: do not reinvent the wheel; prefer free, modifiable, interoperable components whose license cannot change on us (permissive + foundation governance). Orch chose Keycloak for identity (ADR-0017 ACCEPTED by the Owner 2026-12-10 with CONSTRAINTS §4 v1.7, #183 merged); T-0091 paused; build-vs-reuse license check by claude-research; local Keycloak spike by claude-devops.
- 2026-12-12 — Owner signed off T-0090 (merged #173); accepted ADR-0002 A2 + ADR-0013 A1 (G6 option C) and ADR-0016. Open Owner item: #29 (app_auth role, before first external tenant).
- 2026-12-11 — Owner: resume work and start Phase 2 planning/build locally. Wave 1 cards T-0090…T-0097 created.
- 2026-12-11 — Phase 1 gate re-run (T-0016 stage 3, PR #162): G1, G4, G6 local, G7 local PASS; G3 PASS up to AWS; G2 needs branch protection (Owner); G5 + cloud parts need AWS. No engineering blocker.
- 2026-12-11 — Phase 1 hardening merged (T-0059…T-0086: CI gates, IaC guardrails G0–G15, restore drill in CI, cargo-deny, commit identity, private-content guard, bootstrap-migrate image + ECR, migration-set hash guard). Phase 1 gate re-run (T-0016 stage 3) started. Owner decisions #17–#24 added.
- 2026-12-07 — ADR-0014 merged (PR #15): area ownership (team/OWNERSHIP.md), AREA.md maps, owner sign-off, fresh session per card. Owner direction given to claude-orch in the coordination chat the same day. T-0010 and T-0013 done. T-0009 in fix round after security + QA reviews.
- 2026-12-07 — Interview round 2: first value = unified view; connector access design decided (private); biometric connector in scope; CONSTRAINTS v1.4.
- 2026-12-07 — ADR-0007 quality first: planning gate, IDEAS.md, architecture/, specs/, T-0018…T-0022. CONSTRAINTS v1.3.
- 2026-12-07 — ADR-0006 (private): side-by-side strategy; new Phase 3 Connectors; phases renumbered; CONSTRAINTS v1.2.
- 2026-12-07 — claude-jisr created. Q-001 answered → reference map saved (private); Phases 2–3 scope expanded; ADR-0005 proposed.
- 2026-12-07 — Added reference-map role and private knowledge folder, T-0017, CONSTRAINTS v1.1.
- 2026-12-07 — Project moved to C:\dev\Datropix_HR (Owner decision).
- 2026-12-07 — Workspace created from the Owner's plan document (ADR-0001). Phases 0–6 defined, 16 cards in backlog.
