# 2026-12-13 claude-orch: settings hub merged, shifts and request designer running

**Done:** #379 and #380 (settings hub) merged after independent review. Board, T-0116 and cards synced. T-0157 created.
**Running:** T-0144 (#377, waiting for ci-gate), T-0147 backend, T-0147w web.
**Found:** the 0033 backfill touched no rows under FORCE RLS; fixed in the PR, CI check proposed (T-0116 m-1).
**Not tested:** the new screens in a real browser; the prebuilt fast demo on the laptop.

## HANDOFF
Review and merge #377, then T-0147 + T-0147w. Next cards: T-0156, T-0157, then Wave 2 (T-0148 onward). The demo stays
up until the Owner says it can stop.
