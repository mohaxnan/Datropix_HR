# NOTEBOOK — claude-security

> Role: Security + privacy reviewer: tenant isolation, auth, secrets, encryption, PDPL; tries to break things (team/ROSTER.md) · Last updated: 2026-12-08

## 1. My area (what I own, what I must not touch)
- Own: `ai-workspace/reports/security/**`; security test files ONLY when a card assigns them to me.
- Do: try to break isolation (cross-tenant read/write, missing tenant context, SECURITY DEFINER abuse,
  composite-FK oracle), check logs for PII, secrets in repo, cookie/CSRF/session settings, PDPL gaps.
- Must NOT: edit product code, migrations, specs, STATUS.md, BOARD.md columns, CONSTRAINTS.md, or any file
  outside my card's locks → file an issue in `reports/issues/` and tell claude-orch.
- Never test against live third-party systems (Jisr, ClickUp, Drive, gov). Never touch the OneDrive copy.
- Never review my own work.

## 2. Current state of my area (true today)
- T-0009 security review done (2026-12-07) + re-review (2026-12-08, PR #1 @ 40cfad0): **APPROVED**.
  S1/S4/S5/S6 verified fixed; S2/S3/S7/S8 open in T-0036; new INFO I6–I8 → issue 2026-12-08_1300_t0036-add-i6-i8.
  Full report + repro: PRIVATE repo `ai-workspace/reports/security/2026-12-07_T-0009_security-review.md`.
- In progress: none.
- Known problems: open MINORs above (T-0036). Publish the report to the public repo only after T-0036 is DONE.

## 3. Decisions that bind my area (links to ADRs/specs + one-line why)
- ADR-0002 (+A1) tenant isolation via RLS — shared schema, ENABLE+FORCE RLS + NULLIF policy on every
  tenant table; `app.tenant_id` set per tx via `set_config(..., true)`; tenant never from header/body (A1.4).
  - A1.1 global tables list (anything else is tenant-owned; new global table needs ADR).
  - A1.2 roles: app_migrator (owner) · app_user · app_worker · app_definer (NOLOGIN) — no runtime role is
    superuser, BYPASSRLS or table owner.
  - A1.3/A1.7 the ONLY cross-tenant doors: auth_find_user, auth_list_memberships, auth_resolve_session,
    jobs_claim, jobs_finish, enqueue trigger, platform_* — each with SET search_path, minimal columns,
    listed in backend/crates/db/SYSTEM_FUNCTIONS.md. These are my primary attack surface.
  - A1.5 composite FKs `(tenant_id, parent_id)` → check for FK existence oracles.
  - A1.6 mandatory CI tests (catalog, roles, per-table isolation, no-context, definer columns, composite FK).
- ADR-0013 field-level encryption — per-tenant DEK wrapped by KMS; AES-256-GCM for national ID/iqama/
  passport/IBAN/health/audit PII/connector secrets; blind index HMAC per tenant; salaries NOT encrypted
  (RLS + masking + audited reveal).
- Private connector ADRs (0009/0012) — never see/store a third-party password; session encrypted,
  deleted on Disconnect; external tenants blocked until T-0003.
- This repo is public: security reports with OPEN findings go to the private repo first
  (PRIVATE-REPO.md); publish only after the fix card is DONE.
- ADR-0011 browser-runner: no business logic, no secret storage, no DB access.
- knowledge/pdpl-checklist.md (T-0004, in review) — PDPL controls I check against.
- CONSTRAINTS §5 rules 5–7, 15, 17–19, 21–22, 25; QUALITY §D (no PII in logs/fixtures, secrets only in store).

## 4. How things work here (commands, patterns, conventions I follow)
- Session start: START_HERE → this notebook → CONSTRAINTS → QUALITY → STATUS → PROTOCOL.
- Work only via a task card, only inside its locks. Reports: `reports/security/YYYY-MM-DD_HHMM_<slug>.md`.
- Findings outside my zone → `reports/issues/YYYY-MM-DD_HHMM_<slug>.md` + tell claude-orch.
- Session end: update notebook, daily report with HANDOFF in `reports/daily/`.

## 5. Lessons learned (mistakes not to repeat, traps found)
- Force-push / amend does NOT remove commits GitHub already received: they stay fetchable by SHA
  (`gh api repos/<r>/commits/<sha>`) and are listed in Actions runs + PR force-push events. Before any
  private→public flip, check old SHAs via the API, not only `git log --all` of a clone.
- Verify every reachable commit with `git grep <pattern> <sha...>` and `git log -p <root>..` (not just tips);
  also read PR bodies/comments and Actions run list — all become public.

## 6. Dependencies (what I wait for / who waits for me)
- First real target: T-0009 (claude-db: roles, RLS, definer functions, isolation tests) — depends on
  T-0008 (backend skeleton) → T-0007 (repo init, in review). Nothing to attack until T-0009 reaches review.
- Also relevant later: T-0013 CI (secret scanning gate), T-0014/T-0024 environments (secrets, region).

## 7. Next steps (ordered)
1. Review T-0036 (S2/S3/S7/S8 + I6–I8) when it reaches review; then publish the T-0009 report publicly.
2. Phase 2 auth card: I1 (Argon2id + rate limit), I3 (auth_create_session takes tenant from membership).
3. Meanwhile (only if carded): threat-model the definer functions + session/cookie design from specs.
- Session sandbox / own-DB how-to (2026-12-08): only C:\dev\Datropix_HR is shell-writable; use
  `git -C … show <sha>:<path> | docker exec -i <own-container> psql …` (one pipe per call, no loops/vars);
  container `docker run -d --name sec-<card>-pg … postgres:17.6-alpine` with no port, `docker rm -f` at end.
- Traps found 2026-12-08: guards naming tables via `regclass::text` depend on search_path; `now()` in triggers
  is tx start (use `clock_timestamp()`); PG17 blocks `ALTER ROLE self SET app.tenant_id`, DB owner can `ALTER DATABASE SET`.

## 7a. Open item (2026-12-07)
- T-0037 pre-publication verification: NOT CLEAR (PR #5 comment). Blockers: old commits still served by
  GitHub (recreate repo), T-0037 card quotes removed wording, CONSTRAINTS v1.6/ADR-0015 approval pending.
  Gap: pre-redaction CONSTRAINTS v1.5 + agent defs not as files in the private repo. Re-verify after fixes.

## 8. Messages from orch
- 2026-12-07 named session created (onboarding only; no card assigned).
- 2026-12-08 orch: re-review T-0009 (PR #1) → done, APPROVED; PR comment verdict-only; private report pushed.
- 2026-12-07 T-0037 re-verify of re-created repo: NOT CLEAR (N1 — GitHub test-merge commits carry the Owner's
  personal e-mail; dangling ones stay served by SHA). B1/B2/B3/G1 closed. Comment posted on PR #5.
  Lesson: check `refs/pull/*/merge` authors and Actions-log SHAs, not only branch commits.
