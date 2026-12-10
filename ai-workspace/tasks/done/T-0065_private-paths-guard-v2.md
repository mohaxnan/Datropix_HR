# T-0065 — Private-paths guard v2: remaining gaps after T-0057

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-devops (+ claude-security second review) |
| Owner | claude-devops |
| Status | DONE |
| Priority | P2 |
| Depends on | T-0057 |
| Reviewer | claude-qa + claude-security |
| Created | 2026-12-10 (claude-orch, from claude-devops/claude-security/claude-qa notes on #74) |
| Branch | `task/T-0065-private-paths-guard-v2` (off main 9935cbc), worktree `C:\dev\Datropix_HR-wt\claude-devops-t0065` |
| File locks | `.github/scripts/private-paths*.mjs`, `.github/scripts/private-content.*`, `.github/scripts/fixtures/private-paths-variants.txt`, `.github/workflows/ci.yml` (job `private-paths` only), `.github/CI.md` (row `private-paths`), `.github/AREA.md` (rows private-paths, I6) |

## Goal
Close the residual private-path name patterns that T-0057 left open.

## Acceptance criteria
- [x] Every residual case in the private-repo notes for #74 (claude-devops 1/2/5, claude-qa's 17 path forms) has a neutral fixture that now fails, or a written reason why it is out of scope
- [x] No false positive on the current tree

## Already done by later merged work?
Checked first (2026-12-10): `private-paths.mjs`, its tests and fixtures are unchanged on main since T-0057 (#74,
commit 318f4c3); T-0077 / T-0081 / T-0082 touch only `infra/**` and the `iac*` jobs. Nothing of this card was done.

## What changed
1. **Names (claude-qa F1, delta probes + security round-2 nit)** — separator `S` is now ANY run of non-alphanumeric
   characters (double separators, ` - `, `+`); task-card rule accepts a prefix (`card-…`, `copy of …`) with the id
   starting a word; T-0009 report rule accepts both word orders `security…review` / `review…security`.
2. **Outside `ai-workspace/` (devops residual gap 2, qa form 13, final-detail R3)** — the document-family rules
   now cover every path EXCEPT the code roots `backend/ web/ packages/ browser-runner/ mobile/ contracts/ tests/
   infra/ .github/` (they legitimately name the connector / a chat feature). Task-card ids stay limited to `tasks/`
   folders (any root/depth): public daily reports carry those ids in their names (first run found one).
3. **Renamed copy (devops residual gap 1, security round-3 "root fix")** — new content layer
   `.github/scripts/private-content.mjs` + `private-content.sha256`: 97 opaque sha256 hashes of the private repo's
   files (normalised: CRLF/BOM/trailing whitespace; files < 200 bytes are never listed so a short text cannot be
   confirmed by guessing; content already anywhere in public history is dropped — 2 such files, pre-split copies of
   public files). Same CLI as before reads it; missing/empty/malformed list → exit 2 (fail closed).
4. **History (devops residual gap 5)** — `private-paths.mjs --history <range>`: every path and every blob added
   by the commits of the range (`git log -m --raw`, merge commits included) goes through both layers. ci.yml job
   `private-paths`: `fetch-depth: 0` + step on `pull_request` over `HEAD^1..HEAD^2` (same model as secret-scan).

## Out of scope (written reasons)
- Abbreviations / synonyms of the family words (qa final-detail R1, e.g. `conv-log`, `chat`, `transcript`): an open
  synonym list only adds false positives; a copy of a private file is caught by the content layer whatever its name.
- An EDITED copy of a private file: a hash cannot see it; only a human review / canary text could. Accepted limit.
- Private files under 200 bytes: not listed on purpose (guessable from the hash).
- Over-match `conversational-ui.md` (qa R2): accepted, documented in CI.md ("rename it").
- Code roots: names there are not checked (by design, see 2); the content layer covers them.
- The hash list goes stale when the private repo gains files → regenerate (command in CI.md / AREA.md). Decision:
  no automatic sync (the public CI must never read the private repo). Follow-up for claude-orch: add "regenerate
  private-content.sha256" to the private-repo checklist in `ai-workspace/PRIVATE-REPO.md` (not my file).

## Decisions (recorded, Owner speed rule)
- ci.yml hunk is limited to the `private-paths` job (history needs a full checkout); the deploy session's files
  (`infra/deploy`, `deploy-staging.yml`) are untouched.
- MIN_BYTES = 200; normalisation = BOM, line endings, trailing whitespace, trailing blank lines (no other folding).
- Hashes of content already in public history are dropped (it is public already; avoids false positives on old
  versions of public files kept in the private repo — the first full-history run hit one).

## Evidence
- `node --test .github/scripts/private-paths.test.mjs` → **93/93** (was 68): 67 variant fixtures (+16), content
  layer (renamed CRLF/BOM copy caught, edited copy not, short file never listed, CLI exit 1, bad list exit 2,
  committed list well-formed), generator (drops public-history content and short files), history (added-then-deleted
  path AND content caught; clean range passes; merge-commit file read; bad range ≠ 0), current tree exit 0.
- Old-guard proof: the 16 new fixture lines run through origin/main's `private-paths.mjs` → **16/16 passed the old
  guard** (all were real bypasses).
- Real data: the tree test (names + 97 hashes; list generated from private HEAD 6cdb193) → OK; `--history origin/main` (all of main: 930 paths, 1858 blobs) → OK.
- Private mapping residual → fixture / reason: private repo
  `ai-workspace/reports/security/2026-12-10_T-0065_residual-mapping.md`.
- CI: on the pushed PR head (see PR).

## Log
- 2026-12-10 claude-orch: card created
- 2026-12-10 claude-devops: claimed (worktree claude-devops-t0065), built, → REVIEW (claude-qa + claude-security)
- 2026-12-11 claude-orch: merged (see PR), card → done
