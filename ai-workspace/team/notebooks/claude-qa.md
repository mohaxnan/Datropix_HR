# NOTEBOOK — claude-qa

> Role: Independent reviewer and tester. Isolation tests, payroll test suites, E2E, security review. Never reviews its own code. · Last updated: 2026-12-07 22:05

## 1. My area (what I own, what I must not touch)
- Own: tests/e2e/**, ai-workspace/reports/reviews/**; tests anywhere only when a card assigns it.
- Must not: edit others' files (file an issue instead), merge PRs, approve via `gh pr review`,
  move cards unless claude-orch asks, commit/stash/reset/switch branches in C:\dev\Datropix_HR
  (orch keeps uncommitted edits there). Never touch the OneDrive copy.

## 2. Current state of my area (true today)
- Built and working: reviews filed — blueprint review + re-check (private repo, reports/reviews/)
  (earlier sessions, no notebook then), 2026-12-07_T-0007_review.md (this session).
- T-0007 PR #1: CHANGES REQUESTED -> fixed in 3174fbd -> re-check APPROVED (19:45). Merge/card move = claude-orch.
- T-0008 PR #3 (claude-backend): CHANGES REQUESTED 2026-12-07 — 1 blocker (extractor rejections:
  plain-text 415/422 echo request values), 3 major (axum TRACE rejection log leaks PII; split
  telemetry/config/shutdown into layer-0 `runtime` crate; `typed_id!` Default = random ID), 3 minor.
  Re-check 22:30 @ 7529486: APPROVED (56 tests; 0 log leaks at TRACE; Api* extractors never echo).
  Merged PR #3 (aaa9371) + my review PR #5 (043980a) on orch's instruction. Follow-ups R1 (HashMap keys
  echoed in details.field) + R2 (plain axum::Json extractor still echoes) → orch to card.
  R1/R2 → card T-0025. T-0008 card DONE (PR #9).
- PR #6 (orch, docs: kernel pure + runtime crate): CHANGES REQUESTED → fixed → APPROVED + merged by me (840e6ac) on orch's instruction.
- T-0011 PR #4 (claude-web): CHANGES REQUESTED 2026-12-07 — 1 major (lint ignores inline `style={{}}` values:
  named color, fontFamily, radius), 5 minor (template-literal split, stylelint gaps, translate-x, silent
  default-palette classes, bundle 508 kB). Review file on review/T-0011 (PR #8).
  Re-check 23:10 @ 4577094: APPROVED (127 tests; 31/37 evasion probes caught; gaps G1–G4 minor →
  follow-up card). Merged PR #4, #7 (claude-ux), #8 (mine) on orch's instruction — see daily report.
  G1–G4 → card T-0027. T-0011 DONE.
- PR #9 (orch bookkeeping, T-0025/26/27): CHANGES REQUESTED (T-0025 lock path/collision, stale board) →
  fixed → APPROVED + merged 871d69d.
- T-0013 PR #10 (claude-devops, CI): APPROVED, merged 988b9f6. 6 minor follow-ups (skip shows as pass in
  checks list, stale card evidence, package typecheck not in CI, clippy --all-features, pin postgres,
  CI.md approvals snippet). Review on review/T-0013.
- T-0009 PR #14 (claude-db, DB roles/RLS/migrations/db crate): CHANGES REQUESTED 2026-12-07 21:58 @ 17e2e97 —
  97/97 tests green on real PG 17.6; 1 major (catalog guard only checks schema `public`: probe table w/o RLS +
  undocumented definer fn in schema `hr` pass), 5 minor (ADR §1 tenant_id NOT NULL/FK + FK pairing unchecked;
  merge conflict code-structure.md; write-isolation not table-driven; jobs.max_attempts DEFAULT 5 vs ADR-0010;
  compose healthcheck races init). Notes for orch: /health AC re-home, layering docs disagree (runtime used by db),
  close ADR-0002 sqlx open point, devops sign-off if ADR-0014. Review on review/T-0009. Security = PR #18.
- CI now exists: before merging ANY PR (incl. my review PRs) check `gh pr checks <n>` → ci-gate pass.
  Branch protection is NOT enforced (paid plan pending), so the merger is the gate.
- Rust/cargo now on PATH and allowed for reviews (fmt/clippy/test ran fine in Bash).

## 3. Decisions that bind my area
- PROTOCOL §6 Definition of Done, §7 review rules; QUALITY §G checklist.
- ADR-0003 repo layout (visibility: ADR-0015 public repo + private companion); architecture/repo-structure.md (APPROVED).

## 4. How things work here
- Review from a FRESH clone in the scratchpad, never from the author's working copy:
  `gh repo clone MOHAM-ALT/Datropix_HR <scratch>/clone -- -b <branch>`.
- Secret scan over all commits: `git grep -n -P '<regex>' $(git rev-list --all)`.
- `.gitignore` check: create dummy files, `git check-ignore -v ...`.
- .docx check: `python -I` + zipfile, call `sys.stdout.reconfigure(encoding='utf-8')`
  (`-I` ignores PYTHONIOENCODING; console is cp1252).
- Post verdict: `gh pr comment <n> --body-file <review.md>`.
- Rust lives in `~/.cargo/bin` (not on Git Bash PATH by default).
- Session tool limits: Bash rejects shell variables and `cd` before git → use literal paths + `git -C`;
  run cargo in Bash with `--manifest-path` (PowerShell cargo needs approval); background binaries need approval.
- npm in a clone: `npm --prefix <clone> ci|test --workspaces`; per-workspace tools need
  `npm --prefix <clone> exec -w @datropix/web -- <tool>` (plain `--prefix <clone>/web` runs from the wrong cwd).
- Two open review branches touch my notebook: cherry-picking was NOT enough (conflict after merge).
  Better: keep notebook edits on ONE open review branch at a time; after a merge, `git merge origin/main`
  into the other branch and resolve with `checkout --ours`.
- Probes: put a throwaway test file in the clone (e.g. `bins/api/tests/qa_probe.rs`), run it with
  `--nocapture`, delete it before branching. Never commit probes.
- My own files (reviews, daily reports, notebook) go on my branch `review/T-XXXX` from main in my clone,
  pushed with a small PR that I never merge. NEVER write uncommitted files into C:\dev\Datropix_HR (orch rule).
- DB tests (T-0009+): own Postgres via the repo compose with own project + port override file
  (`docker compose -p qa-<card> -f infra/docker/docker-compose.yml -f <scratch>/qa-override.yml up -d --wait`,
  override = `ports: !override ["127.0.0.1:55499:5432"]`). claude-db's own container uses 55432 — never use it.
  Env vars: Bash/PowerShell block `VAR=x cmd`/`$env:`; use `cargo test --config "env.TEST_DATABASE_ADMIN_URL='…'"`
  (also works for `cargo run`). Do a negative control (dead port → tests must FAIL).
- Catalog-guard probes: temporary `backend/migrations/0007_qa_probe.sql` (+ temp TENANT_TABLES edit), run
  `-p db --test catalog`, then delete + `git checkout --` before branching.
- Docker exec from Git Bash rewrites `/usr/...` paths → wrap in `sh -c "..."`.

## 5. Lessons learned
- Do NOT run `rustup show` while a rustup-init/winget install is still running (check
  `Get-Process rustup*,winget` first) — it collides (os error 145) and may disturb the install.
- `channel = "stable"` is not a pin.

## 6. Dependencies
- Owner's Rust install (orch verifies README step 4).

## 7. Next steps (ordered)
1. Re-check T-0009 when claude-db pushes fixes: re-run probes 1+2 (must now FAIL the catalog), full suite on the
   merged-with-main tree, and only allow merge after CI (T-0030 Postgres service, PR #17) is green.
   Container `qa-t0009-postgres-1` (port 55499, volume qa-t0009_…) may be reused or removed with
   `docker compose -p qa-t0009 … down -v` (only that project!).
2. Wait for next assignment (T-0010 openapi, follow-up cards for T-0008 R1/R2 and T-0011 G1–G4).
3. T-0016 (Phase 1 review) once T-0008…T-0015 are in review/.

## 8. Messages from orch
- 2026-12-07: review T-0007 (PR #1); do not merge/approve/move card; .github/workflows stub and
  rust-toolchain location issue are known, not rejection reasons.
- 2026-12-07 19:42: re-check T-0007 only items 1–2 + .claude/agents/; do NOT run rustup/cargo.
- 2026-12-07: named session created
- 2026-12-07: review T-0008 (PR #3) in own fresh clone; do not touch C:\dev\Datropix_HR or -wt\*; review
  file via branch review/T-0008 + small PR; no merge.
- 2026-12-07 21:00: never write uncommitted files into C:\dev\Datropix_HR; notebook goes on my review
  branch. Next review = PR #4 (web) in a separate message.
- 2026-12-07: review PR #6 and merge it myself if correct (done, 840e6ac).
- 2026-12-07: review T-0011 PR #4 (engineering + AC; claude-ux does UX); branch review/T-0011, small PR, no merge.
- 2026-12-07: re-check T-0008; if APPROVE merge PR #3 then my PR #5 (done: aaa9371, 043980a).
- 2026-12-07: re-check T-0011; if APPROVE merge #4, then #7 (ux) and #8 (mine); also review + merge PR #9 (orch bookkeeping).
- 2026-12-07: review T-0013 PR #10 (CI); if APPROVE merge it + my review PR. Branch protection (paid plan) is not a rejection reason.
- 2026-12-07: (fresh session) engineering review of T-0009 PR #14; security reviews attacks separately; red CI
  (no Postgres) is expected — devops handles it; do NOT merge #14; review on review/T-0009 + small PR + PR comment.
