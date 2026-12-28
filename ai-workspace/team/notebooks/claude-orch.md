# NOTEBOOK — claude-orch

> Role: orchestrator / tech lead — plans, interviews the Owner, writes blueprint & specs, assigns
> and reviews work, keeps STATUS/BOARD true. · Last updated: 2026-12-28

## 1. My area
ai-workspace structure, STATUS.md, BOARD.md, phases/, decisions/, architecture/, specs/, IDEAS.md.
I do not write product code.

## 2. Current state
- The live picture is in STATUS.md, "Where the work stands". Read that first; this notebook does not repeat it.
- Project runs on the Owner's Mac since 2026-12-27. No open pull requests at the end of 2026-12-28.

## 3. Binding decisions
ADR-0001…0008 (decisions/README.md). Owner = final approver.

## 4. How I work
- Talk to claude-jisr via cross-session messages; record every answer in its Q&A log (private).
- Owner: short, clear Arabic. Lead with questions that have options; never pad.

## 5. Lessons learned
- 2026-12-07: Owner felt answers were long and vague → keep replies short, concrete, and act.
- Prefer files over repeated agent queries; external checks are named and read-only.
- 2026-12-28: check a merge with `cargo check --workspace --tests`, never with a few `-p` crates. With `-p`, test-only
  features are not switched on and good code looks broken (`Storage::in_memory`).
- 2026-12-28: the reviewers' migration sha256 is taken without comment and blank lines. Compute it the same way before comparing.
- 2026-12-28: give a migration number only to work close to merging. Numbers held by unbuilt slices blocked ready pull requests.
- 2026-12-28: each push to main replaces the pending CI run of main, so push merges in batches.

## 6. Dependencies
Owner answers (STATUS.md "Waiting on Owner"), T-0023 (private).

## 6b. Interview progress
Rounds 1–3 done → conversations (private repo).

## 7. Next steps
1. Requirements interview round 2 (scope of first value, write model, systems, Open API only)
2. Blueprint drafts: architecture → domain model → build order
3. Specs per module with the Owner

## 8. Messages from orch
—

## 2026-12-07 — blueprint drafts session
- Wrote architecture v0.1: system-overview, module-boundaries, repo-structure, extensibility, domain-model (⏳ gov/labor), build-order, design-system.
- ADR-0010 (Postgres job queue) + ADR-0011 (browser-runner: Playwright TS sidecar recommended) — PROPOSED.
- Specs v0.1: platform-core, approvals-engine, connector-jisr, workspace-today-and-employee-360.
- Waiting: 3 background research agents (T-0002 cloud, T-0006 labor, T-0004/5 PDPL+gov). On finish: review → merge into domain-model ⏳ sections + ADR-0004.
- Next: Owner decisions (STATUS #2,#3,#4,#6,#10–#13) → claude-qa review of blueprint → Owner approval → unlock Phase 1 (T-0007…).
- Lesson kept: short Arabic replies to the Owner; decisions via structured questions.
- 2026-12-07 T-0002 cloud research landed → REVIEW. Rec: AWS Saudi (not live yet) / fallback Azure Saudi East. Open legal Q: CST registration for Datropix as SaaS.
- 2026-12-07 T-0004/T-0005 landed → REVIEW. Merge 40 must-store gov fields into domain-model ⏳ (with T-0006). Design impacts: AI off by default + pseudonymize (cross-border), store ID numbers not scans, per-tenant keys for connector sessions, DPIA needed. Muqeem only real API; GOSI/Mudad via partners; Qiwa portal only.
- 2026-12-07 T-0006 landed → REVIEW; all 3 research merged into domain-model (no ⏳ left).
- ISSUE for claude-jisr: a reference-map note (private) cites Art 91 for absence deductions (wrong, Art 91 = property damage) and a "keep 25% of basic" floor not in law; real cap is Art 93 50%. Do not reuse until fixed (owner of file: claude-jisr).
- 2026-12-07 OWNER APPROVED all recommendations: ADR-0002/3/4/5/10/11 ACCEPTED, design defaults, staging AWS UAE synthetic-only. Next: claude-qa blueprint review → one-page Arabic summary → Owner approval of blueprint (#13) → Phase 1.
- 2026-12-07 GitHub = MOHAM-ALT; repo MOHAM-ALT/Datropix is PUBLIC (README only) — asked Owner: make private vs new repo. Nothing pushed.
- 2026-12-07 MOHAM-ALT/Datropix now PRIVATE (verified). T-0007 unblocked except blueprint approval (#13).
- 2026-12-07 CORRECTION: HR repo = MOHAM-ALT/Datropix_HR (new, PRIVATE). MOHAM-ALT/Datropix = umbrella project, not ours; left private, asked Owner.
- 2026-12-07 MOHAM-ALT/Datropix restored to PUBLIC on Owner instruction (verified).
- 2026-12-07 claude-qa blueprint review: APPROVE WITH FIXES (4B/14M/11m). Applied all B + M + most m (CONSTRAINTS v1.5, ADR-0002 A1, new ADR-0012 (private)/0013 PROPOSED, T-0024 prod env, cards T-0007..T-0015 ACs). QA re-check launched.
- 2026-12-07 OWNER APPROVED BLUEPRINT + ADR-0012 (private) + ADR-0013. Phase 1 OPEN. Starting T-0007 (claude-devops).
- 2026-12-07 T-0007 → REVIEW, PR #1 (MOHAM-ALT/Datropix_HR), scan clean. Blocker for T-0013: gh token lacks workflow scope (Owner #16). Rust install via winget running.
- 2026-12-07 Owner: I coordinate only. Created .claude/agents/{devops,db,backend,web,ux,connectors,qa,security,research}. ROSTER updated (claude-db, claude-ux, claude-security). T-0009 → claude-db. claude-qa reviewing T-0007 PR #1.
- 2026-12-07 Created 9 named role sessions (IDs kept locally, not in the repo). Dispatch = claude -p --resume <id>. Fixed .claude/agents YAML (quoted descriptions) — needs commit.
- 2026-12-07 PR #1 + #2 merged. Worktrees C:\dev\Datropix_HR-wt\T-0008 / T-0011. Dispatched T-0008 → claude-backend session, T-0011 → claude-web session (claude -p --resume, acceptEdits + allowlist). Next: claude-qa (+ claude-ux for web, claude-security later) review each PR.
- 2026-12-07 Decision: layer-0 split kernel (pure) + runtime (bins only); TenantId no Default. T-0008 CHANGES REQUESTED (PII echo in JSON rejection = blocker) → back to claude-backend.
- 2026-12-07 T-0008 DONE (PR #3 merged by claude-qa). T-0025 created (input hardening). Starting T-0009 (claude-db), T-0010 (claude-backend), T-0013 (claude-devops) in worktrees.
- 2026-12-07 Owner: NO GitHub Pro for now. Merge gate is procedural: reviewers merge only when ci-gate is green (gh pr checks). Second reviewer account not needed without protection.
- 2026-12-07 Owner direction → ADR-0014: area ownership map, AREA.md per area, owner sign-off when touching another's yard, fresh session per task (cost + focus). Cards T-0028, T-0029.
- 2026-12-07: PR #15 fixes after claude-qa review (CHANGES REQUESTED): OWNERSHIP one-glob rows + last-match-wins + fallback + shared own-file paths + owner-absent rule; ROSTER aligned to fresh-session-per-card; PROTOCOL §5 merge rule; README↔AREA.md relation; T-0028 testable ACs; T-0029 split per role (T-0029/32/33/34); T-0031 OpenAPI follow-ups; T-0010/T-0013 cards → done.
- 2026-12-13 Settings hub on main (#379 + #380). T-0144 (#377) red → migration backfill hid behind FORCE RLS, fixed by claude-backend. T-0147 + T-0147w run in parallel (contract first). T-0157 created from the fixed-values list. Lesson: agents must wait on `ci-gate` with a time limit, never `gh pr checks --watch` (it hung 50 min).
- 2026-12-13 (evening) On main: request designer (#382, #383), settings follow-up (#384), speed (#385), no auto-approval of money (#388), tasks (#389, #390), fast demo (#391), loans backend B1 (#392), demo sign-in upgrade (#393). Migrations up to 0036. T-0163 created from the #392 review. New modules wait for the full inventory.
- Lesson: a demo start that "answers 200" proves little. Signing in as a user on an UPGRADED demo found a wrong sign-in step that a fresh database never shows.
- Until loans W1 exists there is no screen to record a payout, so a newly approved loan is not deducted. Say this to anyone who tests loans.
- 2026-12-28 (night) The Owner approved the payroll run design. T-0278 + T-0279 are first on 2027-01-02; the private acceptance list is the scope, line by line. Lesson: an approval that lives only in a local folder and in memory is not safe. Store the prototype and open the card the same evening.
- 2026-12-29 The Owner approved loans + payroll settings. T-0280 opened; T-0279 S1 starts first. Lesson: compare a settings page with the cards already open; half of it was already carried by T-0250 and T-0251.
