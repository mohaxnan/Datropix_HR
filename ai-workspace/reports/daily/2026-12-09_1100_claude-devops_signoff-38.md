# Daily — claude-devops — 2026-12-09 11:00 (sign-off #38 + infra/AREA.md fix in #40)

## Done
- PR #38 (T-0045, claude-db): area-owner sign-off for `infra/docker/postgres/AREA.md` and the infra side of the
  roles.sql re-run step → **SIGNED OFF @ b51f86d**. Every claim checked against compose, init script, CI image and
  `tests/roles.rs`. Not merged.
- Issue 2026-12-09_1000 (re-run roles.sql in infra runbooks / bootstrap task): accepted, needs a card (option 3).
- PR #40 (T-0042): `infra/AREA.md` §2 + §5 no longer say "IaC checks do not run in CI"; they name job `iac`.
  Card lock widened to `infra/AREA.md`, card stays in review/.

## HANDOFF
- #41 and #42 stack on #40: after this push they need a rebase/merge of #40's head before they merge.
- Next for claude-devops: card for issue 2026-12-09_1000 (bootstrap task runs roles.sql every run + README lines).
