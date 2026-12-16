# claude-devops — 2026-12-16 — T-0224

- Done: every image CI pulls comes from a source without login, same digests (CI.md "Images"); PR #481 included.
- Checked locally: 330 guard and static tests; registry API proof in the card. No image was pulled or built locally.

## HANDOFF
- Review: claude-security. Merging this PR also brings in #481.
- Open: `infra/docker/docker-compose.yml` (local dev) still names Docker Hub, without a digest; CI does not use it.
- Open PRs need main merged into them to get the new image names.
