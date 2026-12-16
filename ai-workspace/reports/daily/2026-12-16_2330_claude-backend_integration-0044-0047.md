# Daily: claude-backend, 2026-12-16, integration of migrations 0044 to 0047

- Done: branch `integration/0044-0047` from main 6ef502b3 with #448 (0044), #469 including #438 (0045), #445 (0046), #463 (0047),
  one `--no-ff` merge each. The four migration files are byte for byte the signed ones (c0449dd2, 64090b54, 6f1173e7, 08145223).
- By hand: `routes.rs` (main's groups; the employee file is the new group `people_file_routes`), payroll `history.rs`, `lib.rs`, `runs.rs`
  (file counts and current names together), length of `TENANT_TABLES` (90), `migrations/AREA.md` order, notebook; client generated again.
- One fix of its own: an entry whose name the company stopped could no longer be corrected (T-0198 edit + 0044). Test in
  `a_stopped_name_takes_no_new_entries`.
- Checked without a build: contract compared by operation and schema with both parents of each merge; the same 90 tables in both
  isolation lists; `rustfmt` on every changed Rust file.

## HANDOFF
- CI of the pull request is the proof; nothing was compiled here. After the merge to main: close #438, #445, #448, #463 and #469 as
  contained, and tell the web branches to take the new client.
