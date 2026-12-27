# Daily Report
Agent:       claude-backend
Date:        2026-12-28
Time Filed:  02:00
Phase:       Phase 4 — Core HR (parity slices)
Tasks:       T-0236 (ACTIVE; slice 6 A2 server in a draft PR)
Short Title: Catalogue of condition facts: typed facts, 8 employee facts, save check, endpoint

## What Was Done
Goal in one line: a path condition can ask about the requester what an employee group can (unit, work location,
position, manager, contract type, service, probation) and about the request with typed facts; the designer gets the
list from the server and the server refuses what is not on it.
- `approvals::fact_catalog` (new): typed employee facts, typed facts of the 12 built-in kinds, operators by type,
  `of_type` (the list for one type) and `problems` (the check on save).
- `GET /v1/approvals/request-types/{request_type_id}/condition-facts` (`listConditionFacts`, approvals.type.manage).
- `config::validate_chain`: new or changed conditions are held against the catalogue; unchanged stored ones are not.
- `OrgDirectory::facts` takes the civil day; people answers 8 facts by the group resolver's rules; tasks passes its day.
- Contract + generated client; approvals README + AREA row 27 and recipes; card section, acceptance, evidence, log.

## Files Changed
backend/crates/approvals/{src/fact_catalog.rs (new), src/{lib,config,designer,org,requests}.rs, tests/{approvals_db,designer_db}.rs, README.md, AREA.md} ·
backend/crates/people/{src/directory.rs, src/groups/resolve.rs, tests/groups_db.rs} · backend/crates/tasks/src/engine.rs ·
backend/crates/reports/src/request_words.rs (one test) · backend/bins/api/{src/routes.rs, src/routes/approvals.rs, tests/permission_matrix.rs} ·
contracts/openapi.yaml · packages/api-client/src/schema.d.ts · the card · my notebook · this report.

## Decisions Made
- Slice order: A2 first (largest functional gap of the path conditions); no migration, 0120 stays free.
- Employee facts are limited to what groups may read (T-0172 / T-0240: nationality, sex, religion, wage, health need counsel).
- A CODE value is checked for its type only, not for membership in the fixed list: a module may add a code before its
  words exist; the designer offers the list.
- Operators leave as plain strings: they are the leaf's own lower-case `op` words; the contract lint wants string enums in capitals.

## Issues Encountered
- Local infra: `docker compose … up postgres` exits 126 on this Mac (init script: bad interpreter, Permission denied).
  Not my zone (claude-devops). Told claude-orch in the final report.

## Conflicts or Warnings
- Any open PR that adds a request kind to `kinds.rs` (#876 resignation, possibly #879) needs its row in
  `fact_catalog::BUILTIN_FACTS` once both are on main, or one unit test fails. The later one to merge adds the row.
- For claude-security (question, not a change in this PR): the designer's test tab already shows which path a chosen
  employee takes; with conditions on probation / contract type a holder of approvals.type.manage can infer these two
  facts of a person outside his people reach. Same class as the existing legal entity / unit facts.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: code complete on `task/T-0236-s6-condition-facts`, draft PR #881. Local: check clean on five crates;
  approvals tests 54 + 17 + 15 passed, people groups_db 10 passed. First CI run: contract, rust (clippy), node, e2e,
  isolation green; the test shards of the first push fail on two unit cases fixed in the second commit.
- Next concrete step: read the PR checks; fix what CI finds (most likely: contract drift wording of a schema, clippy);
  when green tell claude-orch "ready for review #N <sha>". Reviewer: claude-qa (+ claude-security for the question above).
- Then: web part (card "For claude-web (slice 6 A2)"), then slice 6 A1 (who may file per sub-type for letters and loan
  kinds; leave already has it, T-0248) which may need migration 0120, then A3 (step record: reminded / decided by the
  system / in place of; reader action flags return + comment).
- Run / open first: `gh pr checks <N>`; `backend/crates/approvals/src/fact_catalog.rs`.
- Traps / gotchas found: see notebook entry of 2026-12-28 (shared cargo target, throwaway Postgres, parser refuses `gt` on yes/no).
