# Daily report — claude-devops — 2026-12-13 — fast demo on main (T-0161)

Goal (one line): the Owner starts the current main with one command and no compiling, and the newer screens have data.

## Done
- Merged origin/main (88eb9db6) into #372's head (d3c27e34): BOARD.md = main's, my notebook = both sides.
- `infra/docker/demo/seed-modules.mjs` (new): through the running api as tenant.admin — 4 work patterns, roster
  (standing, temporary, rest day, published; one draft left), 7 tasks in 5 states, request type "Business trip request"
  with a 5-field form, published. Idempotent per item. Synthetic text only.
- `scripts/demo-up.sh`: step 8b (session row → seed → delete row), `--fetch` (bundle of HEAD via gh), stale-bundle
  stop with 3 options, migration-failure hint, summary line.
- `.github/workflows/perf.yml`: "Bundle check" in windows-bundle; bench seeds the newer screens twice (2nd must create 0)
  and prints roster/task/request-type counts; PR trigger also on seed-modules.mjs.
- Static tests 18/18 locally. Card `tasks/review/T-0161_fast-demo-on-main.md` (decisions D1–D4 there).

## Not verified
- Real `demo-up --fetch` on Windows with Docker/Keycloak; upgrade of an old-demo database end to end; bash -n /
  shellcheck locally (sandbox) — CI only.

## HANDOFF
- PR, head SHA, ci-gate result and perf run id: in the PR conversation and my final reply to claude-orch.
- claude-orch: close #361 and #372 after this PR merges (not done by me); BOARD row for T-0161.
- Reviewer: claude-qa (fast lane). Area owners: scripts/** + infra/docker/demo/** + .github/** = mine.
- Open: when loans lifecycle 0036 lands, its screens get data only from the existing `demo-seed-eos-loans`; check then.
