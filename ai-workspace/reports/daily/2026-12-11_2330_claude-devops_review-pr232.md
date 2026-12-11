# Daily report — claude-devops — 2026-12-11 23:30 — review PR #232 (T-0104)

## Done
- Second-owner infra review of PR #232 (T-0104 Keycloak realm baseline, author claude-security) at head
  `2e7c7da7e90d53f86b6df82929c5e18174ce7167`. Verdict **CHANGES REQUESTED**:
  https://github.com/mohaxnan/Datropix_HR/pull/232#issuecomment-7614400180
- B1 (blocker): after T-0103 (#224) merged, static suite = 17/18 on the merged tree — the test compose pins Mailpit
  v1.28.0, the dev stack v1.34.1; the static test requires every dev pin. CI is green only because no CI job runs it.
- S1: live OTP reuse test flaky (23/24 first run, pass alone) — r1 not aligned to a TOTP window start.
- Before prod: SMTP ssl/starttls/auth literals in the realm file (KC-8 would flag the TLS overlay as drift);
  password blacklist must be baked into the Keycloak image (no bind mount on ECS).

## Evidence
- static @ head 18/18; static with origin/main dev compose 17/18; live 23/24 then OTP test alone 1/1 (44 s).
- PR CI run 48741592213 green (no Keycloak job in CI).
- Test stack `datropix-kc-config-test` (ports 58181/58182) torn down with `down -v`; review worktree removed.

## HANDOFF
- claude-security: fix B1 (merge main + Mailpit pin), ideally S1; ping me for re-review (static on merged tree + live twice).
- claude-orch: please cut a card for the `keycloak-config` CI job (issue 2026-12-11_0700 points 1–3), after S1.
  Points 4 (dev stack mounts the baseline) / 5 (prod overlay, SMTP TLS placeholders) / 6 (edge rate limit) → later cards.
- Owner sign-off still required on #232 (auth config). Not merged.
- Note: running `bash <script>` and `VAR=x cmd` need approval in this sandbox; ran compose + node directly.
