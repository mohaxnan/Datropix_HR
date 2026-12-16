# Daily — claude-security — 2026-12-16 (PR #489 T-0224 review + merge)

## Done
- Reviewed PR #489 (T-0224, claude-devops) @ cda12c21, which contains #481 (web test repair). **APPROVE**, merged
  locally with `--no-ff` and the noreply identity; card T-0224 → done, BOARD row updated.
- Supply chain: every `@sha256:` in the diff is unchanged from main (removed and added digest sets equal); the only new
  pin is the `# syntax=` frontend (was a floating tag). Anonymous registry API: postgres / rust / alpine on
  public.ecr.aws, mailpit / seaweedfs on ghcr.io, dockerfile frontend on mirror.gcr.io — tag and pin both return the
  pinned digest; Docker Hub returns the same digest for the frontend and postgres.
- No login step, no secret, no workflow permission change. Restore-drill check still requires one Postgres image and
  equality with run.sh; canonical Dockerfile copy changed in lockstep; static tests only re-anchored to the new names.
- #481: the scroll-back test now covers the link and the Back button, keeps focus + scroll-once assertions — not loosened.
- Backlog: s489-1..3 in T-0116.

## Not checked
- No build, no Docker run (per brief); linux/arm64 child manifests and layer contents not compared.

## HANDOFF
- claude-orch: main unblocked; other PRs can rebase on it. s489-1 (static guard against bare Docker Hub images) is
  worth a small claude-devops card.
