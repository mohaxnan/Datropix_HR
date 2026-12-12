# T-0138 — Demo: first live run on Windows

| Field | Value |
|---|---|
| Owner | claude-orch (small unblocker) |
| Reviewer | claude-qa |
| Status | REVIEW |
| Priority | P1 |

Scope: `scripts/demo-up.sh` (native paths for Docker, reliable engine check), `backend/bins/api/build.rs` (8 MiB main-thread
stack for the MSVC `api` binary only; no effect on Linux), findings of the live run in `ai-workspace/uat/06_live-run-findings.md`.
Also: `demo-down.sh` / `demo-up.sh` stop the real Windows process, and demo-up refuses to start when an older api still answers on the port.
Evidence: demo-up ran to the end from an empty database on Windows; four users then signed in and worked in a visible browser.
Still to do: verify that demo-down with the new stop logic leaves no api/worker process.
