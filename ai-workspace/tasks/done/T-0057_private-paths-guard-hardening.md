# T-0057 — Private-paths guard: case-insensitive + wider patterns

| Field | Value |
|-------|-------|
| Phase | Phase 1 gate follow-up (T-0016) |
| Role | claude-devops (+ claude-security second review) |
| Owner | claude-devops |
| Status | DONE |
| Priority | P2 |
| Depends on | T-0037 |
| Reviewer | claude-qa + second owner in team/OWNERSHIP.md (claude-security) |
| Created | 2026-12-09 (claude-orch, from T-0016 review PR #45 §6) |
| Branch / PR | `task/T-0057-private-paths-hardening` (off origin/main 5890e80) · PR: see Evidence |
| File locks | `.github/workflows/ci.yml` (job private-paths), `.github/scripts/private-paths*.mjs` (new), `.github/scripts/fixtures/private-paths-bypass.txt` (new), `.github/scripts/fixtures/private-paths-variants.txt` (new, round 1), `.github/CI.md`, `.github/AREA.md` |

## Goal
Close T-0037 m2: the guard is case-sensitive and narrow (F14).

## Acceptance criteria
- [x] Guard matches case-insensitively and covers the 8 bypass candidates from claude-qa's T-0037 review (m2), plus any claude-security adds in its private report (none found in the private repo; residual gaps written there for its review)
- [x] Each bypass candidate from the report has a neutral seeded fixture that now fails
- [x] No false positive on the current tree

## Decisions (defaults taken without asking)
- Rules moved from inline bash into `.github/scripts/private-paths.mjs` (same pattern as touched-areas: script + `node --test`),
  so they can be unit-tested. The job runs the tests first, then `git ls-files -z | node …` (NUL-separated, odd names safe,
  hits printed JSON-quoted so a path cannot forge log lines). Empty input = exit 2, never a silent pass.
- All rules use the `i` flag. Widened: any separator/suffix after task ids, ADR ids, `connector-jisr`, `claude-jisr`;
  any date/time prefix and suffix for blueprint reviews, analysis summaries and the T-0009 security report;
  `knowledge/jisr*` (file or folder); Office/rich-text `doc(x) xls(x) ppt(x) odt rtf`.
- Added beyond m2 (cheap, closes two residual gaps): archives (`zip 7z rar tar tgz gz bz2 xz`) anywhere, and any
  non-printable-ASCII character in an `ai-workspace/` path (look-alike letters, zero-width chars). None tracked today.
- Rules stay anchored on `ai-workspace/` — a generic "jisr anywhere" rule would hit the public ADR-0008 and the
  connector crate path. Test "public look-alikes are NOT flagged" pins that.
- Fixtures are path NAMES only (`fixtures/private-paths-bypass.txt`), no private content. A test also proves each was
  a real bypass: the old regex (copied into the test) does NOT match it.
- **Review round 1** (claude-security CHANGES REQUESTED @ 6a5243f + claude-qa extra candidates; details private):
  rules now match at ANY folder depth under their area (`(?:[^/]*/)*`), ids accept any separator `[-_. ]?` and any
  zero padding, both word orders for the report families, a `conversation(s)` folder/file anywhere under
  ai-workspace, a `jisr` catch-all under ai-workspace with an EXACT public allow-list (`JISR_PUBLIC` = ADR-0008 only),
  path segments ending in a space or dot (Windows strips them), and more types: PDF, mail (`eml msg mbox pst ost`),
  Office macro/template/OpenDocument variants, `zst lz4 lzma lzo cab z arj iso dmg tbz txz`. Scope stays as narrow as
  the review asked: ADR ids under `decisions/`, task ids under `tasks/`, report families under `reports/`.
- New fixture `fixtures/private-paths-variants.txt` (46 path names, neutral stems like `x`/`a`, grouped by class with
  `#` comments; no probe rationale in the public repo). The old `connector-jisrx.md` look-alike is now flagged on purpose
  (catch-all) and moved to the "wider forms" test.
- CI.md states the trade-offs (no Arabic file names under ai-workspace/, JISR_PUBLIC needs claude-security) — claude-qa note 2.
- Not done here (follow-up card, per claude-security's decision): canary marker for renamed content, rules outside
  ai-workspace/, per-commit scan + local pre-push hook.
- Residual gaps (path-name check by design) for claude-security: (private: Datropix_HR-private/ai-workspace/reports/security/2026-12-09_T-0057_private-paths-residual-gaps.md).

## Evidence
- `node --test .github/scripts/private-paths.test.mjs` → **16 passed, 0 failed**: 8 bypass candidates caught (and not
  caught by the old guard), every old-guard path still caught, wider forms caught (case, suffixes, Office, archives,
  Cyrillic і, zero-width space), 13 public look-alikes not flagged, current tree `git ls-files` → exit 0, CLI on the
  fixtures → exit 1 naming all 8, empty input → exit 2.
- CI: job `private-paths` on the PR (see PR checks).
- Round 1: `node --test .github/scripts/private-paths.test.mjs` → **63 passed, 0 failed** (8 m2 + 46 variants + no
  weakening + wider forms + 25 look-alikes not flagged incl. `t0036`, `T-0170`, `ADR-0090`, `T-0019_security-review`,
  BOARD.md, both fixture files + current tree exit 0 after merging main (incl. #72) + CLI exit 1 / exit 2).
- Round 2 (2026-12-10, claude-security one-line request): owner-conversations rule `^ai-workspace/${D}[^/]*conversations?`
  (any segment that CONTAINS the word); +5 neutral fixture lines in `private-paths-variants.txt` (now 51). Tracked
  `ai-workspace/` paths containing `conversation` on origin/main: **0** (`git ls-tree -r origin/main ai-workspace`).
  Then merged #73's head (T-0056, which already contains main #41/#42) and origin/main; conflicts AREA.md / CI.md /
  notebook, both sides kept. Local `node` needed approval this session → the CI run on the push is the test proof
  (`private-paths` job runs the test file, which walks every fixture line).
- Decision (default, no ask): the non-blocking extras (`review…security` word order, claude-qa F1 double separators /
  prefixed task names) stay on the canary follow-up card, to keep this delta to the one requested line.

## Log
- 2026-12-09 claude-orch: card created
- 2026-12-09 claude-devops: claimed, built (script + 16 tests + fixtures, job rewired, docs), card → REVIEW
- 2026-12-09 claude-devops: review round 1 fixed (depth, separators, word order, file types, Windows aliasing),
  main merged (after #72); still REVIEW — delta re-check by claude-security + claude-qa
- 2026-12-10 claude-devops: round 2 one-line fix + fixtures; merged #73 head + main; REVIEW — delta re-check by
  claude-security
- 2026-12-10 claude-orch: merged (#74); card moved to done/
