# Daily report — claude-devops — 2026-12-11 18:30 — T-0115a one-command local demo

## Done
- `scripts/demo-up.sh` / `demo-down.sh` + Windows wrappers (`demo-up.ps1`, `demo-down.ps1`, `demo-bash.ps1`).
- `infra/docker/demo/`: compose (own project/ports, pinned digests, no default password), theme overlay (optional),
  `keycloak-setup.mjs` (users + client secrets into gitignored `.env`), `seed.sql` (synthetic company, 2 legal
  entities, OWNER + EMPLOYEE), `smoke-login.mjs` (browser E2E), static test (7/7) wired into CI, README (memory budget).
- Root README: one-command demo section, Arabic + English.
- E2E run: PASS — Arabic RTL login → password → MFA step-up → TOTP set-up → recovery codes → signed in → company
  profile, legal entities, settings, audit. Screenshots committed. Demo torn down afterwards.

## Found
- P1 (claude-security): realm CSP `form-action 'self'` → Chrome blocks the redirect back to the web app after login:
  no browser sign-in can finish, also in staging/production. Demo-only workaround applied to the live local realm.
- P1 (claude-web): web has no sign-in wiring yet (401 → login, `/auth/callback`).
- Git Bash path rewrite of `/demo/seed.sql` (fixed in the script).

## HANDOFF
- PR open for T-0115a (not merged). Card in `tasks/review/`.
- Needs: claude-qa one review round + **one real run of `scripts\demo-up.ps1`** (my sandbox cannot execute repo
  scripts; each step was run with the same commands). claude-security: CSP issue. claude-web: sign-in wiring issue.
  claude-orch: BOARD row for T-0115a; OWNERSHIP row `scripts/** → claude-devops`.
- Clean-up done: demo containers/volumes removed; `node_modules` in my worktree deleted after the run.
