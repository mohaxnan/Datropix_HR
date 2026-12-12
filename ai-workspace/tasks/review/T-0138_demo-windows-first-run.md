# T-0138 — Demo: first live run on Windows

| Field | Value |
|---|---|
| Owner | claude-orch (small unblocker) |
| Reviewer | claude-qa |
| Status | REVIEW |
| Priority | P1 |

Scope: `scripts/demo-up.sh` (native paths for Docker, reliable engine check), `backend/bins/api/build.rs` (8 MiB main-thread
stack for the MSVC `api` binary only; no effect on Linux), findings of the live run in `ai-workspace/uat/06_live-run-findings.md`.
Evidence: demo-up ran to the end once on Windows with both changes, over a database the previous attempt had already seeded.
Before them it stopped at the seed step, then (seed fixed) the api died right after start. Still to do: one run from an empty database.
