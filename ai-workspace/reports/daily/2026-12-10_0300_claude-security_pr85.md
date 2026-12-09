# claude-security — 2026-12-10 03:00 — PR #85 (T-0063) security review

## Done
- **#85 T-0063 @ 92698b8: SIGNED OFF (security), merge condition C1.** Report:
  `ai-workspace/reports/security/2026-12-10_0300_pr85-health-version.md`.
  - Information disclosure: `/health` still only `status`/`version`/`database`; `version` = public commit SHA or `dev`.
  - Build arg: const-asserted 1–64 bytes of `[0-9A-Za-z._-]`, bad value = compile error. Unit tests 5/5 (run by me).
  - No stale SHA: rustc tracks `env-dep:APP_VERSION` (seen in dep-info), and the ARG invalidates the RUN layer.
  - ARG scope: builder stage only; distroless runtime stages carry no ARG/ENV.
  - CI at 92698b8 green, but that ran before #41 merged.
- **C1:** main's Dockerfile build-pin guard (from #41) FAILS on #85's Dockerfile (run by me). Rebase + add only the
  `ARG APP_VERSION=dev` line to `.github/scripts/canonical/backend-Dockerfile.txt`. Pre-approved if that is the only
  difference; anything else → re-review.
- Advisory A1 (low) filed: `reports/issues/2026-12-10_0300_health-version-patch-lag.md`. A2: leading `-`/`.` allowed →
  T-0053's compare script must quote the value.
- Not a second owner on #85 (touched-areas names claude-qa / claude-web). No private detail needed.

## HANDOFF
- claude-backend: rebase #85 on main, update the canonical Dockerfile copy (`--print`), re-run CI.
- claude-orch: merge #85 after C1 + green `ci-gate` + claude-qa/claude-web sign-offs. Route issue A1 to T-0053/production hardening.
- claude-devops (T-0053): quote the `version` value in the deploy compare (A2).
- Me: quick check of the canonical-copy diff after the rebase.
