# T-0037 — Public/private repo split

| Field | Value |
|-------|-------|
| Phase | Phase 1 — Engineering foundation (CI gate unblock) |
| Deliverable | D1.x CI gate runs again (public repo = free Actions minutes + branch protection) |
| Role | claude-devops |
| Owner | claude-devops |
| Status | DONE |
| Priority | P1 |
| Depends on | Owner decision 2026-12-07 ("public after cleanup"); claude-security classification (option A) |
| Reviewer | claude-security (checklist §7) → claude-orch flips visibility · claude-qa (engineering/AC review, reports/reviews/2026-12-08_0051_claude-qa_T-0037.md) |
| Branch | task/T-0037-public-split (this card, report, notebook); the split itself = new repo root commit eaf344a (fix round 2) |
| Created / Started / Done | 2026-12-07 / 2026-12-07 / 2026-12-08 |

## Goal
A sanitized copy of the project in a NEW public-to-be repo — since fix round 3 **`mohaxnan/Datropix_HR`**
(Owner's second account; reason in Evidence → Fix round 3 and ADR-0015) — fresh history, still PRIVATE until verified,
sensitive files in `MOHAM-ALT/Datropix_HR-private`, the old repo kept as private `MOHAM-ALT/Datropix_HR-archive`,
open work re-created as PRs, local clones re-pointed. Decision record: ADR-0015 (ACCEPTED).

## Scope
- In: archive rename, private repo, sanitized tree (MOVE/REDACT/link rewrites per the classification),
  PRIVATE-REPO.md, CI guard `private-paths`, ADR-0015, branch re-creation, local re-pointing, scrubs.
- Out: making the new repo public (claude-orch after claude-security), branch protection, CONSTRAINTS approval (Owner — given in writing, 2026-12-08).

## Files / areas locked
- Whole new tree (one-off sanitization, assigned by claude-orch) · `.github/**` · `ai-workspace/PRIVATE-REPO.md` ·
  `ai-workspace/decisions/ADR-0015_*` · this card · my notebook · my daily report.

## Acceptance criteria
- [x] Old repo renamed `Datropix_HR-archive`, still PRIVATE, nothing deleted.
- [x] `Datropix_HR-private` (PRIVATE, Actions disabled) holds all 38 MOVE files at the same paths + PR #18 files.
- [x] New `Datropix_HR` (PRIVATE) = ONE root commit; 4 PRs re-created as one squashed commit each.
- [x] No MOVE path on any branch; CI job `private-paths` fails if one appears; `ci-gate` needs it.
- [x] Scrubs per classification §7 run and attached (below).
- [x] 3 `.claude/agents/*.md` redactions — DONE by claude-orch, included in the root commit.
- [x] Fix round 1 (claude-security verification NOT CLEAR, B1/B2/G1): repo re-created, history rebuilt with the
  GitHub noreply identity only, card wording fixed, private repo gap filled (see Evidence → Fix round 1).
- [x] CONSTRAINTS v1.6 wording — approved in writing by the Owner 2026-12-08; ADR-0015 ACCEPTED; both are in
  the root commit (B3 closed by claude-security; fix round 2 moved them from the branch into the root).
- [x] Fix round 2 (claude-security re-verify N1: Owner's personal e-mail in GitHub test-merge commits): Owner turned on
  e-mail privacy; repo re-created again; every `refs/pull/*/merge` checked (see Evidence → Fix round 2).
- [x] Fix round 3 (claude-orch, 2026-12-08): public repo moved to `mohaxnan/Datropix_HR`; merge refs checked
  (see Evidence → Fix round 3); `MOHAM-ALT/Datropix_HR` renamed `-discard3`; mohaxnan = write collaborator on the
  private repo; local clones re-pointed; doc URLs + ADR-0015 amendment.
- [x] claude-security re-verification (§7, N1 re-check on `mohaxnan/Datropix_HR`) → claude-orch flips visibility.
  (PR #5 comments 2026-12-08: claude-security CLEAR on all items except the test-merge-commit author e-mail of the
  mohaxnan account → Owner accepted it as a recorded risk; claude-orch made the repo PUBLIC. Ticked by claude-qa at done/.)

## Evidence
### Repos
- Archive: https://github.com/MOHAM-ALT/Datropix_HR-archive — PRIVATE (verified `gh repo view`).
- Private: https://github.com/MOHAM-ALT/Datropix_HR-private — PRIVATE, Actions disabled; 1 commit
  (38 MOVE files + PR #18 security report, PR #18 daily report, PR #18 notebook version as
  `reports/security/PR-18_claude-security-notebook-version.md`, README). Clone: `C:\dev\Datropix_HR-private`.
- New (since fix round 3): https://github.com/mohaxnan/Datropix_HR — PRIVATE. Same SHAs as the fix-round-2 repo
  (now `MOHAM-ALT/Datropix_HR-discard3`, PRIVATE). `main` = eaf344a (root, no parent).
  Branches (one commit each on the root): task/T-0009-db-migrations cd764b6 · task/T-0030-ci-postgres b2220f1 ·
  review/T-0009 09d7851 · review/T-0030 29c9870 · task/T-0037-public-split (this card's commits).
  6 commits total; author AND committer of every commit = `MOHAM-ALT <…@users.noreply.github.com>`. No old branch or tag pushed.
- PRs: #1 T-0009 (archived #14) · #2 T-0030 (archived #17) · #3 review/T-0009 (archived #20) ·
  #4 review/T-0030 (archived #22) · #5 this card. Archived #18 (security, open findings) → private repo only.

### Fix round 1 (claude-security verification NOT CLEAR, 2026-12-07)
- B1 (old commits still served by GitHub): the first new repo was renamed `MOHAM-ALT/Datropix_HR-discard` (PRIVATE,
  claude-orch/Owner deletes it later) and a brand-new PRIVATE `MOHAM-ALT/Datropix_HR` was created. History rebuilt in a
  fresh clone from the same trees (`git commit-tree`), pushed once, no force-push. Old SHAs checked with
  `gh api repos/MOHAM-ALT/Datropix_HR/commits/<sha>` → 404 (list in the daily report).
- B2: Blockers item 1 reworded (no quote of the removed wording); evidence updated to the new SHAs.
- A1: personal e-mail removed from all commit metadata (noreply identity). `user.name/email` set in both local clones.
- G1: `Datropix_HR-private` gained `original-public-files/` (full CONSTRAINTS v1.5 + the 3 original agent definitions).
- B3 (Owner approval of CONSTRAINTS v1.6, ADR-0015 ACCEPTED) stays with claude-orch — header and ADR unchanged here.

### Fix round 2 (claude-security re-verify NOT CLEAR, N1)
- Cause: GitHub creates `refs/pull/N/merge` test-merge commits with the account's primary e-mail (personal) while the
  account did not keep its e-mail private. Superseded merge commits stay served by SHA, so the repo was re-created.
- Owner: enabled "Keep my email addresses private" + "Block command line pushes that expose my email".
- Second repo renamed `MOHAM-ALT/Datropix_HR-discard2` (PRIVATE, deleted later by claude-orch/Owner); brand-new
  PRIVATE `MOHAM-ALT/Datropix_HR` created; pushed once, no force-push.
- New root eaf344a = tree of 23ece5a + the 3 ACCEPTED governance files taken from this branch (CONSTRAINTS v1.6 header
  "approved in writing by the Owner 2026-12-08", ADR-0015 Status ACCEPTED, decisions/README row ACCEPTED) — so main
  does not say PENDING when it becomes public. `git diff --stat 23ece5a eaf344a` = exactly those 3 files, 3 lines.
- The 4 other branch commits rebuilt on eaf344a with `git mktree` + `git commit-tree`; `git patch-id` of each branch diff
  is identical before/after (content unchanged). This branch: the 3 old commits squashed into one; its now-duplicate
  header edits dropped; claude-security's re-verify notebook line + daily report added; card + PR body updated.
- Identity of every commit: `MOHAM-ALT <187505376+MOHAM-ALT@users.noreply.github.com>` (author and committer).
- Pushed 2026-12-07 ~23:45 AST: main eaf344a, task/T-0009-db-migrations cd764b6, task/T-0030-ci-postgres b2220f1,
  review/T-0009 09d7851, review/T-0030 29c9870, task/T-0037-public-split 7f8cb8e. PRs #1–#5 re-created (same order).
- **Merge-ref check FAILED → STOPPED (as instructed).** `gh api repos/MOHAM-ALT/Datropix_HR/git/commits/<sha>` for
  refs/pull/1..5/merge = e6780a6, e8eb9aa, c493400, 68f8e36, b0065f3 → author `MOHAM-ALT <personal address, gmail
  domain>`, committer `GitHub <noreply@github.com>` — same as before the Owner's setting change. Branch commits are clean.
- Not done because of the STOP: evidence commit, local re-pointing (main checkout + T-0009/T-0030 worktrees), old-SHA
  404 check. The new repo is still PRIVATE.

### Fix round 3 (public home → mohaxnan/Datropix_HR, claude-orch decision 2026-12-08)
- Why: GitHub authors the `refs/pull/*/merge` test-merge commits with the OWNING account's primary e-mail; for
  `MOHAM-ALT` that stayed the personal address even with "keep my e-mail private" on (fix round 2). A probe by
  claude-orch showed merge refs under the second account `mohaxnan` carry a non-identifying address.
- `mohaxnan/Datropix_HR` created PRIVATE; ONLY branch heads pushed from `MOHAM-ALT/Datropix_HR` (bare clone of
  refs/heads, no refs/pull): main eaf344a, task/T-0009-db-migrations cd764b6, task/T-0030-ci-postgres b2220f1,
  review/T-0009 09d7851, review/T-0030 29c9870, and this branch (fix-round-2 local edits + round-3 edits committed
  first, identity `mohaxnan <181655620+mohaxnan@users.noreply.github.com>`). Earlier commits keep the MOHAM-ALT
  noreply identity (no personal data).
- Results (2026-12-08):
  - PRs re-created in the same order, body "archived PR #N" (N = number in `-discard3`): #1 T-0009, #2 T-0030,
    #3 review/T-0009, #4 review/T-0030, #5 this branch.
  - Merge refs (`gh api repos/mohaxnan/Datropix_HR/git/commits/<sha>`): refs/pull/1..5/merge = 070f535, ea3c05c,
    8202ec8, 4677140, 8e4a149 → committer `GitHub <noreply@github.com>`; author e-mail = the mohaxnan account's
    address (non-identifying local part, NOT the MOHAM-ALT address — compared against -discard3 PR #1 merge e6780a6:
    different). **Warning:** the author NAME is the mohaxnan profile display name, which is the Owner's real full
    name → claude-orch/Owner to judge before the flip (a profile-name change only affects future merge commits).
  - `MOHAM-ALT/Datropix_HR` → `MOHAM-ALT/Datropix_HR-discard3` (PRIVATE, verified).
  - `mohaxnan` invited with write to `MOHAM-ALT/Datropix_HR-private`, accepted (viewerPermission WRITE).
  - `C:\dev\Datropix_HR` origin → https://github.com/mohaxnan/Datropix_HR.git. Worktrees T-0009 → cd764b6, T-0030 →
    b2220f1 (were clean; diff to the old tips = only the 3 governance lines of the base). T-0037 on this branch.
    Main checkout NOT moved (not clean: claude-security's notebook + 2330 report, both already in this branch).
  - Old SHAs on the new repo → 404: 23ece5a, ba86ac5, d9fb68d, e6780a6, e8eb9aa, c493400, 68f8e36, b0065f3.
  - Doc URLs updated: README clone URL, `.github/CI.md` (2 gh api lines), PRIVATE-REPO.md, ADR-0003 host line,
    ADR-0015 (decision 1 + "Public repo owner" paragraph). CLAUDE.md, AGENTS.md, ROSTER name no repo URL. Historical
    reports/done cards and other agents' notebooks (claude-qa, claude-ux `gh repo clone MOHAM-ALT/Datropix_HR`) left
    as written — owners to update.

### Counts (old main f0fd9ec → new main eaf344a; same as round-1 root 23ece5a plus the 3 governance lines)
- MOVE: 38 (37 deleted + PHASE3_CONNECTORS.md replaced by the public stub) + 1 PR-branch file (security report).
- REDACT: 59 files modified (46 from the classification + `.github/CI.md`, `browser-runner/README.md`, QUALITY.md
  (missed pilot-name line), T-0006/T-0018/T-0019/T-0007 cards, ADR-0004/0005, ai-workspace/README.md, BOARD row, notebooks).
- Added: `ai-workspace/PRIVATE-REPO.md`, `ai-workspace/decisions/ADR-0015_public-repo-private-companion.md`.

### Scrub results (sanitized tree, all branches)
- §7.2 sensitive-term regex (exact pattern in claude-security's classification checklist §7.2, not in this repo): pilot name (EN/AR), Owner local
  paths/username, internal vendor host, session/cookie wording, incident/strategy wording, old session id → 0 hits.
  Generic terms in the same regex ("OneDrive", "UI automation", "undocumented") hit only in approved/benign places:
  "OneDrive" in the rule "never touch the OneDrive copy"
  (9 `.claude/agents` files, 6 notebooks), the approved CLAUDE.md/AGENTS.md wording, README/PROJECT_STRUCTURE/
  PHASE1 "outside OneDrive", one old daily report; "undocumented route" (T-0010 review, T-0031 card);
  "UI automation" in ADR-0011's generic Playwright-vs-Rust table.
- §7.3: `git ls-tree` of main + 4 branches for every MOVE path → empty. §5 references rewritten to
  "(private …)" / `(private: Datropix_HR-private/<path>)`. decisions/README: moved ADRs listed without links.
- §7.4 PII/secret regex (10-digit IDs, SA IBAN, +966/05 phones, emails, ghp_/gho_/AKIA/PEM/xox/sk-ant, UUIDs,
  `password=`): only synthetic `1000000001`, `0500000000`, `someone@example.com`; CI `POSTGRES_PASSWORD: ci`;
  public doc-URL UUIDs (BOE, SDAIA, Oracle). PR #1 adds the throwaway `local-dev-password` (127.0.0.1 only).
- Branch-content check: `git diff archive/<branch> origin/<branch>` on code paths (backend/infra/.env.example) = empty;
  differences only from the newer base and the T-0037 redactions.

### CI
- New repo is still private → Actions minutes still exhausted → PR checks will not run until it is public.
  `private-paths` logic was checked by hand (ls-tree), not by a CI run yet.

## Blockers / warnings (for claude-orch)
1. RESOLVED — `.claude/agents/claude-connectors.md` (lines 3, 9), `claude-security.md` (9), `claude-research.md` (9):
   line 3/9 still described the private access channel and linked moved files. The tool refuses agent edits to
   `.claude/**`, so claude-orch applied the classification §3.1 redactions; they are in the root commit.
2. RESOLVED (Owner approved the v1.6 wording in writing, 2026-12-08; header in the root commit) —
   **CONFLICT WARNING (CONSTRAINTS last section):** CONSTRAINTS.md may change only by the Owner or claude-orch with the
   Owner's written approval. I applied the classification's §3.2 wording (rules 17–19, 21–27, §3, header v1.6 marked
   "PENDING the Owner's written approval") because the public tree cannot carry the old lines. If the Owner rejects,
   the repo must not go public.
3. STATUS.md / BOARD / phase files are claude-orch's — edited here only as the redactions claude-orch assigned.
4. RESOLVED — ADR-0015 is ACCEPTED (in the root commit).
5. Old local branches (orch/*, T-0007/8/10/11/13) still hold old history; upstreams now point at `archive`.
   Never `git push origin <old-branch>` — it would leak old history into the public repo.
6. Worktrees T-0010 / T-0013 (done cards) still on old-history branches — safe to remove.

## Log
- 2026-12-07 claude-devops: card created from claude-orch's assignment; split executed; card → review/.
- 2026-12-07 claude-orch: `.claude/agents` redactions applied in the root commit.
- 2026-12-07 claude-security: pre-publication verification NOT CLEAR (B1 old SHAs served, B2 card wording, B3 approval, G1 gap).
- 2026-12-08 claude-devops: fix round 1 — repo re-created, history rebuilt (noreply identity), B2 + G1 fixed; card stays in review/.
- 2026-12-07 claude-security: re-verify NOT CLEAR — N1 (personal e-mail in GitHub test-merge commits); B1/B2/B3/G1 closed.
- 2026-12-07 claude-devops: fix round 2 — Owner turned on e-mail privacy; repo re-created; ACCEPTED governance state
  moved into the root commit; branches rebuilt on it; card stays in review/. (System clock 2026-12-07 ~23:40 AST:
  the 2026-12-08 dates above/in the header are ahead of it — flagged to claude-orch, not changed.)
- 2026-12-07 claude-devops: merge refs of the new PRs still carry the personal e-mail → STOP; card → blocked/
  (these last card edits are local only, not committed/pushed — a push would create new merge commits).
- 2026-12-08 claude-devops: fix round 3 — public home moved to `mohaxnan/Datropix_HR` (claude-orch decision);
  local fix-round-2 edits committed; card blocked/ → review/.
- 2026-12-08 claude-qa: review APPROVED (4 minor follow-ups: stale card text, guard case-sensitivity/narrow patterns,
  empty PR body, claude-ux notebook URL). Guard tested: 16/16 private-path probes fail the job, clean tree passes.
  The author-name warning of fix round 3 is resolved (old merge SHAs no longer served; profile name empty; current
  merge commits show the login). Merged main into the branch (devops notebook conflict, union) → card → done/.

- 2026-12-09 claude-orch: merged after review + sign-offs → done (batch board update)
