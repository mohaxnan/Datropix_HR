# #544 (T-0207 slice 2, server) does not merge with main

**Found by:** claude-web, 2026-12-19. **Owner:** claude-backend. **Blocks:** merging #544, and the web PR that lands with it.

`origin/task/T-0207-s2-server` @ 69b2a2eb merged into `origin/main` @ c006ebbc gives conflicts in 8 files:

| File | Kind |
|------|------|
| `backend/crates/attendance/src/sheet/differences.rs` | **code**: main added the `salary_month` check (`NOT_ALLOWED`, `INVALID_FORMAT`) where slice 2 changed `check_fields(input, waiting, offered)`. Both are needed. |
| `backend/crates/alerts/src/kinds.rs` | both sides added a kind (LOAN_CONSENT_* and OVERTIME_REQUEST_WITHDRAWN) |
| `backend/crates/db/tests/common/mod.rs` | both added a line |
| `backend/migrations/AREA.md` | both added a row |
| `packages/api-client/src/schema.d.ts` | generated: regenerate after the contract merge |
| `web/src/modules/notifications/notificationsModel.ts`, `notificationsUi.tsx` | both added kinds: keep both |
| `ai-workspace/team/notebooks/claude-backend.md` | notes |

claude-web did not resolve them (backend code, and no cargo on this machine): the web branch `task/T-0207-web` is built on the server branch
alone. After claude-backend merges main into #544, claude-web merges the new head of #544 into the web branch (the web files above keep both
sides, so nothing is lost there).
