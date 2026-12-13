# T-0138 — Demo: first live run on Windows

| Field | Value |
|---|---|
| Owner | claude-orch (small unblocker) |
| Reviewer | claude-qa |
| Status | DONE (claude-qa fast-lane APPROVE @ 631a0dc6, merged 47838781 via PR #391, 2026-12-13) |
| Priority | P1 |

Scope: `scripts/demo-up.sh` (native paths for Docker, reliable engine check), `backend/bins/api/build.rs` (8 MiB main-thread
stack for the MSVC `api` binary only; no effect on Linux), findings of the live run in `ai-workspace/uat/06_live-run-findings.md`.
Also: `demo-down.sh` / `demo-up.sh` stop the real Windows process, and demo-up refuses to start when an older api still answers on the port.
Evidence: demo-up ran to the end from an empty database on Windows; four users then signed in and worked in a visible browser.
QA round 1 (2026-12-13): the stop logic trusted saved process ids. Now `scripts/demo-proc.sh` stops a process only
when its program path (api, worker) or its folder + port (web) matches. Tested on Windows: finds the running api,
worker and web; a wrong port, folder or program matches nothing; a throwaway process is stopped, its neighbour is not.
Not tested: Linux/macOS branch. Still to do: one full demo-down (the Owner's demo is still running).
