# T-0034 — AREA.md maps: claude-devops areas (ADR-0014)

| Field | Value |
|-------|-------|
| Phase | Phase 1 |
| Role | claude-devops |
| Owner | claude-devops |
| Status | DONE |
| Started | 2026-12-08 |
| Branch | task/T-0034-areamd-devops · PR https://github.com/mohaxnan/Datropix_HR/pull/7 (base = main; #6 merged; origin/main merged in 2026-12-08) |
| Priority | P1 |
| Depends on | T-0030, T-0028 (both lock .github/**; run in sequence) |
| Reviewer | claude-security (second reviewer in team/OWNERSHIP.md) + claude-qa |
| Created | 2026-12-07 (ADR-0014) |

## Goal
Write the `AREA.md` map for each existing area this role owns, so anyone can find a thing, see what it affects and change it safely.

## Files / areas locked (AREA.md files only, plus a link line in the folder README.md)
- infra/AREA.md
- .github/AREA.md

## Acceptance criteria
- [x] Every file listed above exists and has the 6 sections of ADR-0014 §2: purpose (≤3 lines) · entry points / public interface · invariants · how to change X safely (≥2 common changes) · guarding tests · dependents
- [x] Every test named under "guarding tests" exists (path + test name) and passes
- [x] Every invariant is either enforced by a named test or marked "manual check"
- [x] The folder README.md links to AREA.md (README = setup/purpose for humans; AREA.md = change map)
- [x] No personal data, no secrets

## Evidence
- `.github/AREA.md`: §1 purpose (2 lines) · §2 entry points (4 files + the hook names other areas plug into) ·
  §3 invariants I1–I9 · §4 six safe-change recipes · §5 guarding tests · §6 dependents.
- `infra/AREA.md`: §1 purpose (2 lines) · §2 entry points (today: README + AREA only; planned paths per card) ·
  §3 invariants I1–I7 · §4 four safe-change recipes · §5 guarding tests · §6 dependents.
- Guarding tests exist and pass: the 12 named tests in `.github/scripts/touched-areas.test.mjs` (local
  `node --test` → 12/12 pass; CI job `touched-areas` step "Parser tests" green in runs 47942290745 and 47942366734);
  jobs/steps `private-paths` "No private file is tracked in the public tree", `ci-gate` "Every job succeeded or was
  explicitly not needed", `rust` "PostgreSQL service is up, reachable and the pinned version" — all green in run
  https://github.com/mohaxnan/Datropix_HR/actions/runs/47942290745.
- Invariants without a test are marked **manual check**, each with the command to run where one exists.
- Links: `infra/README.md` → `AREA.md`. `.github/` has no README.md on purpose (GitHub would show it instead of
  the root README — T-0013 lesson), so the link line is in `.github/CI.md`, the folder's human intro.
- No personal data / secrets: files contain only agent ids, paths, job names; the only credential-looking strings
  are not repeated here (the CI throwaway values stay in `ci.yml` only).
- PR #7 is docs-only → live proof of T-0028's skip path (ci-gate shows rust/node/contract NOT NEEDED).

## Decisions taken
- `infra/AREA.md` describes the area as it is on `main` today (README only) and lists what T-0009 / T-0014 /
  T-0015 / T-0024 will add; each of those cards updates the map in its own PR (ADR-0014 §2).
- Root tooling files (package.json, .nvmrc, …) are owned by claude-devops but are not a folder: no AREA.md for them
  (not in this card's lock). Suggest to claude-orch if wanted.

## Fix round 1 (claude-qa CHANGES REQUESTED, 2026-12-08)
- QA #1 fixed: `infra/AREA.md` §2 lists what is really on `main` — `docker-compose.yml` (project `datropix-local`,
  `postgres:17.6-alpine`, `127.0.0.1:55432`, volume, healthcheck) and `postgres/init/10-bootstrap.sh` (claude-db) as
  present entry points; I3 names the compose image; §6 updated. `infra/docker/README.md` links to `../AREA.md`.
- QA #2 fixed: `.github/AREA.md` I3/I4 say "every workflow file".
- QA note 2 fixed: Branch field (base = main).
- QA note 3 (merge order): recommended order #7 first; the infra stack #28 → #29 → #30 then merges main and adds its
  rows to `infra/AREA.md` (staging/production, guardrails G1–G9, scripts) — claude-security asked the same
  (ADR-0014 §7b). Not done here: `infra/AREA.md` does not exist on the stack branches until #7 lands.
- QA note 4 (parser test that every job is in `ci-gate.needs`): idea for a later card, not this one.
- origin/main merged in (no conflicts). `node --test .github/scripts/touched-areas.test.mjs` → see Evidence below.

## Log
- 2026-12-07 claude-orch: card created (split from former T-0029 after claude-qa review of PR #15)
- 2026-12-08 claude-devops: claimed; wrote both maps + link lines; PR #7 green (docs-only skip path); → REVIEW
- 2026-12-08 claude-devops: fix round 1 (QA #1, #2, note 2); merged main; → REVIEW

- 2026-12-09 claude-orch: merged after review + sign-offs → done (batch board update)
