# T-0066 — Dockerfile pin follow-ups

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-devops |
| Owner | claude-devops |
| Status | DONE |
| Priority | P3 |
| Depends on | T-0043 |
| Reviewer | claude-qa + claude-security |
| Created | 2026-12-10 (claude-orch, from claude-qa N1 and claude-security N6-1 on #41) |
| Branch | `task/T-0066-dockerfile-pin-followups`, STACKED on `task/T-0065-private-paths-guard-v2` (shared `.github/CI.md`, `.github/AREA.md`, ci.yml) — merge T-0065 first |
| File locks | `.github/scripts/dockerfile-build-pin{,.test}.mjs`, `.github/scripts/canonical/backend-dockerignore.txt` (new), `.github/workflows/ci.yml` (job `repo-guards` only), `.github/CI.md` (row `repo-guards`), `.github/AREA.md` (row dockerfile-build-pin) |

## Goal
Tighten the canonical Dockerfile check.

## Acceptance criteria
- [x] Comments or blank lines before `# syntax=` are rejected or normalised so the check matches what Docker reads
- [x] .dockerignore is pinned the same way as the Dockerfile (canonical copy + test)
- [x] Seeded fixtures prove both

## Already done by later merged work?
Checked first (2026-12-10): on main the pin still kept every directive-looking line of the leading comment/blank
block (`canonicalLines` unchanged since T-0043 round 6); T-0072/T-0075 only changed `backend/Dockerfile` and its
canonical copy; no `.dockerignore` pin existed. T-0077/T-0081 are infra-only. Nothing of this card was done.

## What changed
1. **Directives = what BuildKit reads.** BOM on line 1 dropped (Docker does too); directives are only the leading
   run of `# key=value` lines with a known key (`syntax`, `escape`, `check`); the first blank line, ordinary or
   unknown-key comment, or instruction ends the run. Decision: **reject** (not silently normalise) any
   directive-looking line Docker would ignore, and a repeated directive (Docker refuses the file) — a line that
   reads like a directive but is not one misleads a reviewer. Directive spelling/indentation stays verbatim.
   `--print` also refuses such a file (exit 1, prints nothing).
2. **`.dockerignore` pin.** New canonical copy `.github/scripts/canonical/backend-dockerignore.txt`; compared as
   Docker's ignorefile reader sees it (BOM, column-1 `#` comments, blank lines, surrounding whitespace ignored; an
   indented `#` IS a pattern; order and every pattern compared verbatim, no path cleaning = stricter than Docker).
   Also fails when `backend/Dockerfile.dockerignore` exists (BuildKit reads it INSTEAD of `.dockerignore`).
   CLI `--print-ignore` / `--check-ignore … --canonical … --dockerfile …`; new step in `repo-guards`.

## Decisions (recorded, Owner speed rule)
- Reject over normalise for misplaced directives (see 1). Only the BOM is normalised, because Docker drops it.
- Tests in a new file `dockerfile-build-pin.test.mjs` (added to the existing repo-guards test step); older pin
  tests stay in `clippy-forcewarn-check.test.mjs`.
- `backend/.dockerignore` belongs to claude-backend (T-0052): from now on a change there also updates the canonical
  copy in `.github/` (same rule as the Dockerfile) → told in the daily report HANDOFF.
- `backend/bins/bootstrap-migrate/tests/acceptance.Dockerfile` (test image, not shipped) is out of scope.

## Evidence
- `node --test .github/scripts/dockerfile-build-pin.test.mjs` → 21 tests; with clippy-forcewarn-check + clippy-allow-guard
  + private-paths: **180/180**.
- Seeds: D1–D7 directive forms (comment / blank / whitespace-only / unknown key before `# syntax=`, escape after a
  blank, repeated syntax, directive-shaped comment mid-file) all refused; BOM accepted; cosmetic comments after the
  block accepted. **Old check (origin/main) accepted 5 of 7** (D1–D4, D7) — real mismatches with Docker.
  I1–I6 `.dockerignore` seeds (new exception, env exclusion removed, order, indented `#`, leading `*` removed,
  edited pattern) all refused; cosmetic forms accepted; per-Dockerfile ignore file → exit 1. (Before: no pin, so
  every I-seed passed.)
- Real files: `--check backend/Dockerfile` OK; `--check-ignore backend/.dockerignore` OK (10 patterns).
- actionlint 1.7.7 on ci.yml: clean. CI: on the pushed PR head (see PR).

## Round 2 — claude-security CHANGES REQUESTED @ d6d768e (one item)
Finding: `dockerignoreLines` used JS `trim()`, which strips more than Docker's reader (Go `strings.TrimSpace`),
so an invisible character could make the guard see the canonical pattern while Docker reads another (detail:
private repo, security report 2026-12-10 PR141-142).
Fix (fail closed, no mirroring of Go's tables): new **character gate** `charsetErrors` runs BEFORE any comparison
(`checkCanonical`, `checkDockerignore`, `--print`, `--print-ignore`). Allowed: printable ASCII 0x20–0x7E + tab,
one UTF-8 BOM at byte 0, LF/CRLF line ends. Everything else (non-ASCII, C0/C1 controls, DEL, lone CR, zero-width,
bidi, NBSP, U+0085, U+2028, a 2nd BOM, astral tags) → error, no comparison. After the gate every normaliser in the
script can only strip space/tab — the same set Docker strips.
Decisions: (a) **Dockerfile comment exception**: an ordinary comment line AFTER the first instruction may carry
readable non-ASCII text (Docker discards the whole line; the real `backend/Dockerfile` — claude-backend's file —
has → and — in comments, lines 33/79) but no control/invisible/bidi character. Lines before the first instruction
(directive area) and every instruction/continuation line stay strict. (b) `.dockerignore`: no exception at all.
(c) Test seeds use `\u{…}` escapes, never literal invisible characters.
Evidence round 2:
- Seeds C1–C14 (.dockerignore) + F1–F12 (Dockerfile) + CLI test: all refused with a character error; exhaustive
  test over every BMP code point outside printable ASCII + tab (+ 4 astral) → all refused.
  **Same 27 new tests against the old code (d6d768e): 27/27 fail, 9 seeds passed the old check outright.**
- `node --test` dockerfile-build-pin + clippy-forcewarn-check + clippy-allow-guard + private-paths: **209/209**.
- Real files: `--check backend/Dockerfile` OK; `--check-ignore backend/.dockerignore` OK (10 patterns).
- #141 merged (b99e063) → #142 retargeted to main; branch merges cleanly with origin/main.

## Log
- 2026-12-10 claude-orch: card created
- 2026-12-10 claude-devops: claimed (worktree claude-devops-t0065, stacked on T-0065), built, → REVIEW (claude-qa + claude-security)
- 2026-12-10 claude-devops: round 2 — character gate (claude-security's one change), stays in REVIEW; delta re-review asked
- 2026-12-11 claude-orch: merged (see PR), card → done
