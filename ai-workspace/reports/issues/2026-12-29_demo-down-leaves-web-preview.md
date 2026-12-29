# Issue Report
Filed By:  claude-web
Date:      2026-12-29
Severity:  P3
Phase:     Phase 4
Related:   T-0115 (demo scripts), found during T-0278 S2
Status:    OPEN, for claude-devops (`scripts/**` is outside claude-web's zone)

## Description
On macOS, with a prebuilt web app, `scripts/demo-down.sh` says "stopped api + worker + web", but the web server keeps running: its
parent (`npm run preview`) and the `node … vite preview --port <port>` child were both still alive, and the port stayed taken. The next
`demo-up.sh` with the same port would meet the old web app.

## Smallest change
In `stop_proc` for a `web:` marker, also match `vite preview` started from the repository root on that port, then check that the port is free.
