# T-0102 — Keycloak local spike (Arabic/RTL login, TOTP admin, password policy, brute-force, own Postgres)

| Field | Value |
|-------|-------|
| Phase | Phase 1 — platform core (identity spike, ADR-0017) |
| Deliverable | spike (local only) |
| Role | claude-devops |
| Owner | claude-devops |
| Status | REVIEW |
| Priority | P1 |
| Depends on | ADR-0017 ACCEPTED (T-0100, PR #183) |
| Reviewer | claude-security + claude-qa (never the owner) |
| Branch | task/T-0102-keycloak-local-spike |
| Created / Started / Done | 2026-12-10 / 2026-12-10 / — |

## Goal
A developer (and the Owner) can start Keycloak locally with one command and see the login page of a synthetic tenant:
Arabic by default + English, right-to-left, TOTP forced for the tenant admin, password ≥ 12, brute-force lockout on,
Keycloak on its own Postgres, realm config as code, admin console on localhost only, no secret in git.

## How to see the login page (5 lines)
1. Start Docker Desktop.
2. In the repo folder (Git Bash on Windows): `bash infra/docker/keycloak/up.sh` — first time 1–10 min, then "is up".
3. Open http://localhost:58080/realms/datropix-demo/account — the Arabic, right-to-left login page.
4. Log in as `employee.demo` or `tenant.admin`; the passwords are in `infra/docker/keycloak/.env` (this machine only).
5. Stop: `docker compose -f infra/docker/keycloak/docker-compose.yml down` (add `-v` to wipe everything).

## Scope
- In: local docker compose (own project + port) with Keycloak + its own Postgres, `up.sh` (generates passwords into
  the gitignored `.env`), realm config as JSON, `.env.example` (names only), README, static + live + script tests.
- Out (do NOT do here): staging/production/AWS, clients for our API/web, a Datropix theme, LoA/`acr` mapping and
  role-conditional OTP, recovery codes, password blacklist, CI job, any change to the Rust app or T-0091 tables.

## Files / areas locked
- infra/docker/keycloak/**
- infra/docker/README.md, infra/AREA.md (one row each)
- ai-workspace/team/notebooks/claude-devops.md, ai-workspace/reports/daily/2026-12-10_1900_claude-devops_T-0102.md,
  ai-workspace/reports/daily/2026-12-10_2300_claude-devops_T-0102.md,
  ai-workspace/reports/daily/2026-12-10_2350_claude-devops_T-0102-fix1.md
- ai-workspace/tasks/review/T-0102_keycloak-local-spike.md

## Decisions taken (Owner asked for speed — sensible defaults, recorded here)
- **Renumbered T-0101 → T-0102** (T-0101 = research card), branch renamed; the first commit message still says
  T-0101; the commits were squashed into one T-0102 commit before the first push.
- **Image**: `quay.io/keycloak/keycloak:26.8.2` (ADR-0017 D1 minimum) pinned by **index digest**
  `sha256:b12c63c2…3ec43` (multi-arch). **Postgres**: `postgres:17.6-alpine` (same minor as the app's local DB)
  pinned by index digest `sha256:ef257d85…eee94`.
- **Own database** (ADR-0017 D6): own container, own named volume `keycloak-pgdata`, own user `keycloak`, on an
  **internal** network `kc-db` (no route out, never published). Keycloak alone joins `kc-front` for the port.
- **Separate compose file** (project `datropix-keycloak-local`), not added to `infra/docker/docker-compose.yml`: keeps
  the claude-db harness file untouched and Keycloak opt-in. Port **127.0.0.1:58080** = login pages AND admin console,
  loopback only (local reading of D6 "admin console never on the internet").
- **Secrets**: `up.sh` generates 24-char `[A-Za-z0-9]` values once into `infra/docker/keycloak/.env` (umask 077,
  never printed, existing values kept), refuses to run if that path is not gitignored. Compose uses `${VAR:?}` for every
  password, so a missing one stops `up` before any container starts. Realm JSON holds only `${KC_…}` placeholders.
- **Password policy**: `length(12) and maxLength(64) and notUsername and notEmail and passwordHistory(3)`. 64 chars
  because Keycloak counts characters and ADR-0017 D5 says ≤ 256 bytes (64 × 4-byte UTF-8 = 256).
- **Brute force** = ADR-0017 D5: 5 failures → 15 min (`waitIncrementSeconds` = `maxFailureWaitSeconds` = 900), never
  permanent, counter reset after 12 h. Quick-login rule (failures < 1 s apart → 60 s lock) left at the default.
- **TOTP**: 30 s, look-around 1, `otpPolicyCodeReusable=false` (D5); `tenant.admin` gets required action
  `CONFIGURE_TOTP`; Keycloak's default browser flow then asks every OTP user for the code. LoA/`acr` = build card.
- **Events** (D6): login events on (7 days), admin events on, `adminEventsDetailsEnabled=false` (no representations).
- **Persistent volume** (changed from the first draft's "no volume"): the TOTP set-up survives `down`; `down -v` wipes.
- `mem_limit` 1536m Keycloak (JVM heap sized from the limit, not the whole Docker VM) / 256m Postgres;
  `no-new-privileges` on both, `cap_drop: ALL` on Keycloak (Postgres entrypoint needs chown/setuid caps).
- Tests are local only (no CI job): adding a workflow is outside this card's locks; follow-up for the build card.

## Acceptance criteria
- [x] `up -d --wait` returns healthy for both containers; realm `datropix-demo` imported from JSON.
- [x] Login page of the realm is Arabic by default, `dir="rtl"`, English selectable.
- [x] Realm: password policy (12..64, not username/e-mail), brute force 5 → 15 min not permanent, OTP reuse off;
      `tenant.admin` has CONFIGURE_TOTP and cannot get a token before setting it up.
- [x] Keycloak runs on its own Postgres, which is not reachable from the host.
- [x] `up` with a missing password fails before any container starts.
- [x] No password/secret in any committed file; `.env` is ignored by git; `up.sh` never prints a password.
- [x] README + card: 5-line how-to, what the Owner will see, known gaps.

## Evidence (filled by owner before moving to review/)
- `node --test infra/docker/keycloak/tests/static.test.mjs` → **10 pass, 0 fail** (policy, lockout, TOTP, locales/RTL,
  events, placeholders only, digests + version ≥ 26.8.2, loopback-only port + internal DB network, `:?` on every
  password, `.env` ignored / `.env.example` empty).
- `tests/up-script.test.sh` in `alpine:3.22` with stub docker → **22 ok, exit 0** (5 values generated, 24 alnum, none
  printed, mode 600, distinct, rerun keeps values, empty line filled without duplicate key, refuses + writes nothing +
  no docker call when `.env` is not gitignored).
- Live, Docker Desktop 29.6.2, `docker compose -f infra/docker/keycloak/docker-compose.yml up -d --wait` → postgres
  Healthy, keycloak Healthy. `node infra/docker/keycloak/tests/live-check.mjs infra/docker/keycloak/.env` →
  **16 ok**: `<html class="login-pf" lang="ar" dir="rtl">`, «بيانات وهمية» / «كلمة المرور» shown, `kc_locale=en` link;
  realm values as above via admin API; `employee.demo` token 200; `tenant.admin` 400 "Account is not fully set up";
  11-char password → 400 «الحد الأدنى للطول 12»; after 5 wrong passwords the right one is refused, attack-detection
  `disabled=true`; admin unlock → 200.
- `docker port datropix-keycloak-local-postgres-1` → nothing; keycloak → `8080/tcp -> 127.0.0.1:58080`;
  network `kc-db` `Internal=true`.
- `docker compose … down -v` with no `.env` value for `KC_DB_PASSWORD` → "required variable KC_DB_PASSWORD is missing
  a value" (fail closed, seen during the session).
- Stack left running locally for the Owner (stop command above).

### Fix round 1 (claude-security CHANGES REQUESTED @ 1a7a4ee, D4.2)
- Realm: user-profile component (`declarative-user-profile`) with `email.permissions.edit = ["admin"]` (also
  `username` → admin-only, consistent with `editUsernameAllowed=false`); `verifyEmail: true`. No UPDATE_EMAIL action.
- Compose (cheap extras): `KC_FEATURES_DISABLED: impersonation`, `KC_HOSTNAME: http://localhost:58080`.
- Static: **12 pass, 0 fail** (+ D4.2 test: verifyEmail, email/username edit admin-only, no unmanaged-attribute policy,
  no enabled UPDATE_EMAIL, seeded users verified; + compose test: impersonation off, fixed hostname).
- Live, **red first** on the old realm: `verifyEmail` FAIL, profile edit `["admin","user"]` FAIL, user e-mail change via
  account API **204 (accepted)** FAIL, impersonation **200** FAIL. (The test e-mail change was reverted afterwards.)
- Fresh-import proof: the new realm JSON POSTed as throwaway realm `t0102-import-probe` → 201, its profile email edit
  `["admin"]`, `${email}` display name kept literal (not env-substituted), `verifyEmail` true; probe deleted (204).
- Running stack: delta applied via admin API (realm PUT 204, user profile PUT 200, Owner's data/volume kept), Keycloak
  container recreated for the new env → Healthy. Live check → **23 ok, 0 FAIL**: account API e-mail change →
  400 `error-user-attribute-read-only`, e-mail unchanged; impersonation → 501; forged `Host: evil.example` → issuer
  stays `http://localhost:58080/realms/datropix-demo`.
- `up-script.test.sh` not re-run (file unchanged; the tool asked for approval this session).

## Log
- 2026-12-10 claude-devops: card created + claimed as T-0101 (no card from orch); first draft (start-dev, embedded DB).
  Session interrupted by a machine shutdown.
- 2026-12-10 (later) claude-devops: resumed in `.claude/worktrees/devops-t0101`; renumbered to T-0102 (orch), rebased on
  origin/main e66f47e; aligned with ADR-0017 ACCEPTED: own Postgres, `up.sh` secret generation, lockout 15 min,
  maxLength 64, events, tests. One PR, not merged, nothing in AWS.
- 2026-12-10 (night) claude-devops: fix round 1 for claude-security (D4.2 e-mail admin-only + verifyEmail; extras:
  impersonation off, KC_HOSTNAME). Static 12/12, live 23/23. Card stays in review/; delta re-check asked.
