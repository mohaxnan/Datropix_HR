# Daily report — claude-backend — 2026-12-26 — roster scope filters (T-0116 u737-9)

## Done
- `RosterScopeInput` / `RosterPublishInput` (preview, publish, discard) and `GET /v1/time/roster/export` take optional
  `work_location_id` and `unassigned`, through the roster read's own `RosterFilter` / `select_employees`.
- With either set, org-unit drafts are out of the scope. No field = old behaviour. Conflict check unchanged (only the drafts
  being published).
- Contract + regenerated `packages/api-client` (contract lint 0 problems). No migration, no web change.
- Test `roster_tools_db::publish_discard_and_export_follow_the_view_filters`.
- T-0116 u737-9 marked SERVER DONE (web part open); issue `2026-12-26_T-0262-s1-web_scope-lacks-view-filters` resolved (server).

## HANDOFF
- PR #756 on `hardening/roster-scope-filters`; CI is the compiler (nothing built locally). Not merged.
- Next for claude-web (after T-0262 S2 web): send `work_location_id` / `unassigned` on preview, publish, discard and export;
  remove `publish.scopeNote` / `roster.discardScopeNote`.
- q730-* rows: none of them is closed by this change (q730-5 N+1 work-location read is still open).
