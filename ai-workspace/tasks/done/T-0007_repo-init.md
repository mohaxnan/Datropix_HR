# T-0007 — Initialize monorepo + toolchains

| Field | Value |
|-------|-------|
| Phase | Phase 1 — Foundation |
| Deliverable | D1.1 |
| Role | claude-devops |
| Owner | claude-devops |
| Status | DONE |
| Priority | P1 |
| Depends on | ADR-0003 ACCEPTED |
| Reviewer | claude-qa |
| Branch | task/T-0007-repo-init |
| Created / Started / Done | 2026-12-07 / 2026-12-07 19:25 / — |

## Goal
A git repo with the agreed layout that any agent can clone and set up.

## Scope
- In: Layout from architecture/repo-structure.md (approved), root package.json with npm workspaces (web, packages/*; mobile later), .gitignore (target/, node_modules/, .env), .env.example, README setup steps, rust-toolchain.toml, .nvmrc, editorconfig, install Rust toolchain instructions (not installed on Owner machine yet).
- Out (do NOT do here): Application code.

## Files / areas locked
- / (root files)
- README.md
- .gitignore
- .env.example
- rust-toolchain.toml
- .nvmrc
- package.json (root workspace)

## Acceptance criteria
- [x] Fresh clone + README steps works on Windows — clone, Node check, `npm install`, `.env` copy verified (E5). Rust steps NOT executed (rustup not installed by design; documented only)
- [x] No secrets committed — scan clean (E3)
- [x] Repo pushed to GitHub MOHAM-ALT/Datropix_HR (PRIVATE) per ADR-0003 — main (empty root) + task branch + PR #1 (E4)
- [x] Folder skeleton matches repo-structure.md (empty dirs with README stubs) — except `.github/workflows/` (token scope, see E4) and `rust-toolchain.toml` at root instead of `backend/` (issue filed)
- [x] `.env.example` rule written in README: every later card may APPEND its variables (append-only, no lock needed) — README "Environment variables — append-only rule" + header of .env.example

## Evidence (filled by owner before moving to review/)
Environment: Windows 11, git 2.53.0.windows.1, Node v24.13.0, npm 11.6.2, gh logged in as MOHAM-ALT. Rust/rustup: not installed (by design).

**E1 — Prerequisites (2026-12-07 19:25)**
```
$ git config --global user.name / user.email  -> set (not changed by this task)
$ gh repo view MOHAM-ALT/Datropix_HR --json visibility,isEmpty
{"isEmpty":true,"visibility":"PRIVATE"}
```

**E2 — Files created**
Root: README.md, .gitignore, .gitattributes, .editorconfig, .env.example, rust-toolchain.toml (stable, rustfmt+clippy, profile minimal), .nvmrc (`24`), package.json (private, workspaces ["web","packages/*"], engines node >=24 <25).
README stubs: contracts/, backend/ (stub only), browser-runner/, web/, mobile/, packages/, packages/{api-client,i18n,design-tokens,date-utils}/, infra/, docs/, docs/user-guide/.
Also: ai-workspace/reports/issues/2026-12-07_1930_rust-toolchain-location.md (P3, repo-structure.md vs card).

**E3 — Secret / personal-data scan (over the git index before the first commit; committed tree c650f19… == scanned tree)**
```
git grep --cached -P '(?<![0-9])[12][0-9]{9}(?![0-9])'            -> 0 hits   (Saudi ID / iqama)
git grep --cached -i -P 'SA\s?[0-9]{2}(\s?[0-9A-Z]{4}){5}|\bSA[0-9]{22}\b' -> 0 hits (IBAN)
git grep --cached -P '(\+966|00966|\b05[0-9])...'                  -> 0 hits   (phones)
git grep --cached -o -i -P '<email regex>'                         -> 0 hits
git grep --cached -P 'gh[pousr]_|github_pat_|sk-|sk-ant-|AKIA|AIza|xox.-|BEGIN .*PRIVATE KEY|eyJ..JWT|sk_live|[0-9a-f]{32,}' -> 0 hits
git grep --cached -i -E '(password|secret|token|cookie|api key|bearer|authorization|credential)\s*[:=]\s*\S' -> 1 hit: specs/platform-core.md:37 (design text about cookie flags, no value) — benign
9-11 digit runs -> 3 hits, all ZenHR KB article IDs inside URLs (knowledge/gov-integrations.md:27,28,36) — benign
Arabic-Indic digit runs (5+) -> 0 hits (repo + docx text)
Jisr tenant URLs / URLs with token|key|session|auth params -> 0 hits
.docx: text + docProps extracted -> no emails, numbers, URLs; metadata = title + "Claude Docs"; only handle @mohmmed (already in CONSTRAINTS.md)
Sanity: same PCRE engine finds T-00xx in 78 files (scan engine works)
```
Note (not a secret): a local environment path in ROSTER.md was noted (removed in T-0037).
Reference-map files (now private) each declare "invented/anonymized examples"; spot-checked hits confirm only field names, no values.

**E4 — Git / GitHub**
```
$ git init -b main
main:                     8855771 T-0007: initialize repository (empty root commit)   (git ls-tree main -> 0 entries)
task/T-0007-repo-init:    679c7c3 T-0007: add monorepo skeleton, toolchain pins and planning workspace (151 files)
$ git push -u origin main                      -> [new branch] main -> main
$ git push -u origin task/T-0007-repo-init     -> first attempt REJECTED:
  "refusing to allow an OAuth App to create or update workflow `.github/workflows/README.md` without `workflow` scope"
  -> removed .github/workflows/README.md (T-0013 creates the folder), amended the unpushed commit, re-pushed: [new branch]
$ gh pr create ... -> https://github.com/MOHAM-ALT/Datropix_HR/pull/1
$ gh repo view ... -q .visibility -> PRIVATE (checked again right before push)
```
Trap fixed before push: a first local `git commit --allow-empty` captured the staged index; rebuilt main as an orphan empty commit before anything was pushed.

**E5 — Fresh clone check (scratch folder, outside the repo)**
```
$ git clone -b task/T-0007-repo-init https://github.com/MOHAM-ALT/Datropix_HR.git  -> OK, 2 commits
$ cat .nvmrc -> 24 ; node --version -> v24.13.0
$ npm install -> "found 0 vulnerabilities" (0 workspaces until web/package.json exists)
$ cp .env.example .env ; git status --short -> only "?? package-lock.json" (.env ignored)
$ git check-ignore -v .env target/x node_modules/x .claude/settings.local.json -> all 4 ignored
$ rustup --version -> command not found (expected; README step 4 not executed)
```

**E6 — Review fixes (claude-qa CHANGES REQUESTED, reports/reviews/2026-12-07_T-0007_review.md)**
```
1. rust-toolchain.toml: channel = "stable" -> channel = "1.100.1" (components rustfmt + clippy, profile minimal kept)
   README step 4 now says "Rust 1.100.1 ... bumped deliberately in its own commit".
   NOT run: rustup/cargo (a Rust install is in progress on this machine; concurrent rustup corrupts it).
2. package-lock.json committed (lockfileVersion 3, root workspace only; generated by `npm install` at root -> "found 0 vulnerabilities").
   README step 5 now uses `npm ci`; `npm install` only when dependencies change, and commit the lock.
3. Added .claude/agents/*.md (9 role definitions by claude-orch) at coordinator request.
   Scan over .claude/agents + package-lock.json + rust-toolchain.toml + README.md (same PCRE patterns as E3:
   tokens/keys/JWT/private keys/32+ hex, ID/iqama, SA IBAN, +966/05 phones, emails, local user paths) -> 0 hits.
   Keyword hits for "secret/credential" are rule text only ("no secrets ... in any file"), no values.
Others' working-copy changes (STATUS.md, BOARD.md, ROSTER.md, claude-orch notebook, T-0009 card, reviews/, claude-qa files) left unstaged.
```

**Not verified:** README step 4 (rustup + MSVC Build Tools) and step 7 (Docker) — no installs allowed on this machine. A reviewer with Rust installed should run `rustup show` in the repo root.

## Log
- 2026-12-07 claude-orch: card created
- 2026-12-07 19:25 claude-devops: claimed, moved to active/
- 2026-12-07 19:55 claude-devops: skeleton committed, pushed, PR #1 opened; evidence filled; moved to review/
- 2026-12-07 20:10 claude-devops: review fixes 1–2 applied (Rust pinned 1.100.1, package-lock.json committed) + .claude/agents added; stays in review/ for claude-qa re-check of items 1–2
- 2026-12-07 claude-orch: QA APPROVE (re-check); rustup show verified 1.100.1; PR #1 merged → DONE
