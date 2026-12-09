# T-0056 — Root .gitignore secret patterns + CI secret-scan step

| Field | Value |
|-------|-------|
| Phase | Phase 1 gate follow-up (T-0016) |
| Role | claude-devops |
| Owner | claude-devops |
| Status | DONE |
| Priority | P2 |
| Depends on | T-0013 |
| Reviewer | claude-qa + second owner in team/OWNERSHIP.md (claude-security) |
| Created | 2026-12-09 (claude-orch, from T-0016 review PR #45 §6) |
| Branch / PR | `task/T-0056-gitignore-secret-scan` (off origin/main 5890e80) · PR: see Evidence |
| File locks | `.gitignore`, `.gitleaks.toml` (new), `.github/workflows/ci.yml`, `.github/CI.md`, `.github/AREA.md`, `.github/secret-scan/**` (new) |

## Goal
Defence in depth against committing secrets on a public repo (F10, F5).

## Acceptance criteria
- [x] Root .gitignore ignores *.pem, *.key, id_rsa*, *.p12, .env.* except .env.example
- [x] Pinned secret-scan step in CI (gitleaks pinned by version + sha256) over the PR diff; part of ci-gate
- [x] Seeded fake secret fixture proves the step fails (fixture clearly fake, allow-listed by path)

## Decisions (defaults taken without asking)
- **Scanner**: gitleaks **8.30.1**, the official release tarball, `sha256sum -c` against the digest GitHub publishes
  for the asset (`551f6fc8…f2470eb`). No `gitleaks-action` (needs a licence key for orgs, and one less third-party action).
- **Scope** (a superset of "the PR diff"): (1) the checked-out tree, (2) on a PR every PR commit `HEAD^1..HEAD^2`
  (catches a secret added then removed in a later commit). `fetch-depth: 0` (repo is small). Always runs, docs-only too
  (a secret can sit in a `.md`). Output `--redact`.
- **Proof that it fails** = a self-test step on EVERY run (not a one-off demo): the FAKE fixture
  `.github/secret-scan/fixtures/FAKE-secrets.txt` (a JWT whose payload reads `FAKE-FIXTURE-NOT-A-REAL-TOKEN` + a
  typed generic-api-key) must be found 2/2 with the default rules and no allow-list (`selftest.toml`), and found 2/2
  again with the repo config when copied outside its path → the allow-list is path-exact. Provider-shaped fakes
  (AWS/GitHub tokens) avoided on purpose: GitHub push protection would block the push and they look real in a public repo.
- **Allow-list**: one exact path `^\.github/secret-scan/fixtures/FAKE-secrets\.txt$` in `.gitleaks.toml`
  (narrowed from `FAKE-*.txt` after claude-security note 1: a new file in that folder is scanned).
- **.gitignore extras** beyond the AC: `*.pfx *.jks *.keystore *.ppk id_dsa* id_ecdsa* id_ed25519*`, `*.tfvars`
  (with `!*.tfvars.example`). All key/cert patterns use bracketed letters (`*.[pP][eE][mM]`) so `X.PEM` / `ID_RSA`
  are ignored on case-sensitive checkouts too (claude-qa note 3). `git ls-files -ci --exclude-standard` = empty.
- **Red demo PR** (claude-qa note 1): skipped — the scan steps use gitleaks' default exit code 1 on a finding, and
  the full-history run below exits 1 on the 2 fixture hits, which shows the same exit path locally.

## Follow-ups
- Custom gitleaks rules for our own token formats once they exist (session/CSRF secret names) — claude-security note 3.
- OWNERSHIP.md has no row for root `.gitleaks.toml` (falls to `**` = claude-orch) → orch: add `.gitleaks.toml | claude-devops | claude-security`.

## Evidence
- Local (docker `zricethezav/gitleaks:v8.30.1`, same version as CI):
  - fixtures with `selftest.toml` → **2 leaks found** (rules `jwt`, `generic-api-key`), exit 1
  - whole worktree with `.gitleaks.toml` → **no leaks found** (2.42 MB) — no false positive on the current tree
- **Full-history scan** (claude-security note 2 / claude-qa note 2), 2026-12-09: `gitleaks git --redact
  --log-opts=--remotes=origin` (every public branch, default rules, NO allow-list) → **166 commits, 3.19 MB, 2 findings,
  both the seeded FAKE fixture** (`FAKE-secrets.txt` lines 6 `jwt` and 9 `generic-api-key`, commit e24c63e). No real secret
  in the public history. Exit code 1 on findings (proves the failing exit path).
- Main merged after #72 (T-0051): `ci-gate.needs` = changes, rust, node, e2e, contract, iac, private-paths,
  secret-scan, touched-areas; CI.md + AREA.md keep both sides.
- 2026-12-10 merge-only delta: main merged after #41/#42; conflicts AREA.md (job list + rows) and ci.yml
  (`ci-gate.needs` = changes, rust, node, e2e, contract, iac, repo-guards, private-paths, secret-scan, touched-areas),
  both sides kept, no other change. Local `node` needed approval this session → CI run on the push is the test proof.
- CI on the PR: job `secret-scan` (self-test line `seeded=2 found_without_allowlist=2 found_outside_allowlisted_path=2`) — see PR checks.

## Log
- 2026-12-09 claude-orch: card created
- 2026-12-09 claude-devops: claimed, built (.gitignore, job secret-scan + self-test, docs), card → REVIEW
- 2026-12-09 claude-devops: merged main (after #72), review notes folded in (exact allow-list, case-insensitive
  ignores, full-history scan recorded); still REVIEW — delta re-check by claude-qa + claude-security
- 2026-12-10 claude-devops: approved by claude-qa + claude-security; merged main (#41/#42) — merge-only delta; REVIEW
- 2026-12-10 claude-orch: merged (#73); card moved to done/
