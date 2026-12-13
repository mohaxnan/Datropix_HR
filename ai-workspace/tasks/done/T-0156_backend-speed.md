# T-0156 — Backend speed: per-request grants, batched balances / subjects, payslip render, fewer writes on reads

| Field | Value |
|-------|-------|
| Phase | Phase 1 — demo / UAT support |
| Role | claude-backend |
| Owner | claude-backend |
| Status | DONE |
| Priority | P1 (Owner found the product slow) |
| Depends on | T-0155 (#372, cause list + bench); built on main a59101df (#369 reach, #377 roster merged) |
| Reviewer | claude-qa (never the owner); claude-security for the grant cache (auth path) |
| Branch | task/T-0156-backend-speed · PR #385 (measurement draft #386, do not merge) |
| Created / Started / Done | 2026-12-13 / 2026-12-13 / — |

## Goal
Remove the repeated database work T-0155 found ("Slow endpoints and causes", items 1–7 of
`ai-workspace/tasks/review/T-0155_release-speed.md` on PR #372) without changing any result: money and legal values
equal to the halala, the same permissions, the same rows.

## Scope
- In: item 1 (the per-request GRANT part only), 2 (payslip PDF), 3 (EOS liability N+1 + write on GET), 4 (leave
  report N+1), 5 (attendance summary / report N+1 — on the new T-0144 roster code), 6 (me/summary), 7 (today/alerts
  write on every read; letter PDF's 3 grant reads). Equality tests. A bench knob for 400 employees.
- Out: item 1's SESSION part (resolve + touch + membership in one definer function) — see Decision 2. Any migration
  or index (0034 is taken; none was needed). backend/crates/approvals (T-0147 in progress). backend/crates/db.

## Files / areas locked
- backend/crates/access/{Cargo.toml, src/lib.rs, src/check.rs, src/request_cache.rs (new), src/roles.rs, src/editor.rs,
  tests/request_cache_db.rs (new)}
- backend/bins/api/src/routes.rs, backend/bins/api/src/bin/demo-seed-people.rs
- backend/crates/leave/src/{balances.rs, reporting.rs, payroll.rs}, tests/batched_balances_db.rs (new)
- backend/crates/eos/src/reporting.rs, tests/liability_batch_db.rs (new)
- backend/crates/people/src/{directory.rs, demo.rs}, tests/subjects_batch_db.rs (new)
- backend/crates/attendance/src/{book.rs, report.rs}
- backend/crates/selfservice/src/lib.rs · backend/crates/today/src/generate.rs
- backend/crates/payroll/src/{payslip_pdf.rs, payslips.rs} · backend/crates/documents/src/lib.rs
- ai-workspace/tasks/*/T-0156_*, ai-workspace/team/notebooks/claude-backend.md, ai-workspace/reports/daily/

## Decisions (claude-backend, Owner's speed rule: sensible defaults, recorded here)
1. **Grant cache = one request, one principal** (`access::request_cache`). A tokio task-local that the api creates
   EMPTY around every handler (`routes.rs`, innermost `route_layer`) and that ends with the request's future. On the
   first check, `RoleAccess` reads ALL of the caller's grants once (the same statement as before, without the code
   filter; same rows, same order) and every later check of that request filters them in memory.
   **Why it cannot leak between tenants or users:** (a) nothing is stored in `AppState`, the session or any static —
   the cache only exists inside one request's future, so the next request (and any role change) reads fresh;
   (b) it answers only for the EXACT principal it was filled for (tenant + user + membership, `Principal: Eq`); a
   check for any other principal reads the database and is never stored; (c) the rows were read in the principal's
   own tenant transaction under RLS, and the tenant check (`tx.tenant() == principal.tenant`) runs before the cache is
   used; (d) every write of roles / grants / assignments in the access crate (`assign`, `remove`, scope change,
   `sync_system_roles`, role editor grant writes) clears it, so a request that changes roles and checks again sees
   the change; (e) outside a request (worker, seeds, tests) nothing is cached — the old code path.
   Within ONE request, a role change made by ANOTHER session after the request's first check is seen on the next
   request (before T-0156 it could be seen by a later check of the same request). Every request is short; accepted.
2. **Session part of item 1 left out.** `resolve_and_touch` takes a `SELECT … FOR UPDATE` on the session row and
   commits the touch before the membership lookup; folding it into one definer function changes lock duration and
   ordering in `crates/db` (claude-db's zone, migration needed, 0034 taken). Not provably equal → not done. Follow-up:
   one `SECURITY DEFINER` function `auth_resolve_session(token_hash)` returning session + membership in one round trip
   (needs a migration number; claude-db card).
3. **Batched reads with the SAME rules, proved by tests that compare old and new:**
   - leave: `balances::balances_of(employees, types, as_of)` = 2 statements + the settings once, instead of
     `balance_of` per employee × type (~7 each). The math is `balance_of`'s, applied to rows read in one go
     (`balance_from_rows`). `balance_of` stays for the single-employee endpoints (unchanged) and is the reference.
   - EOS: `leave::payroll::annual_available_for(ids, as_of)` (employee facts in one statement + the batch above),
     instead of `annual_available_x100` per employee (~8 each); liability loop otherwise unchanged.
   - people: `directory::subjects_of(ids)` = 3 statements (facts, unit chains, manager chains with the same depth
     limits and the same "chain stops at the first manager without a user" rule) instead of 3 per employee; used by
     attendance `unit_chains` (every attendance compute) and the monthly summary's scope filter.
     (`people::insights::scope_of` was NOT reused: its TEAM rule walks managers without users too — not equal.)
4. **EOS liability writes nothing on a read any more** unless the company has no EOS rules yet (the only case in
   which `ensure_setup` changed anything; both of its statements are insert-if-missing). Settlements still call it.
5. **today/alerts:** `ensure_schedule` remembers, per process and per tenant id, that the schedule row was SEEN
   committed (schedules are never deleted, the set holds tenant ids only). Letter PDF: its 3 grant reads now cost one
   (Decision 1).
6. **me/summary:** the 7 sections (each its own module service + transaction, unchanged) run concurrently with
   `tokio::join!`; grants come from the cache filled by the summary's own check. Error rule unchanged (403/404 →
   null; any other error fails the call, the first in section order). Peak use: 7 pooled connections for one call
   (pool default 10); a later card may give the summary one shared transaction instead.
7. **Payslip PDF:** `payslip_pdf::prepare` (DB reads) + `Prepared::render` (Typst, blocking thread). The read
   transaction commits BEFORE the render; the audit row is written in a short second transaction AFTER a successful
   render (as before: a failed render writes no audit row). Typst memo: `comemo::evict(10)` instead of `evict(0)`:
   results reused by every render (stdlib, layout, fixed labels) stay warm; anything not reused within 10 renders is
   evicted. Memo entries are keyed by input hashes, so they can only answer an identical input
   (`documents` test `a_warm_memo_gives_the_same_pdf_as_a_cold_one`: A, B, A warm == cold, byte for byte).
   The Typst `Library` is still built per call (the inputs live in it; the T-0155 note "cache the library" would need
   Typst internals — not done).
8. **Bench knob:** `demo-seed-people` reads `DEMO_EMPLOYEE_COUNT` (default 40, 1–2000). The first 40 employees are
   byte-identical to before (identifier formats rewritten to equal forms: `1{n:09}` == `10000000{n:02}` for n < 100).

## Acceptance criteria
- [x] Items 1 (grants), 2, 3, 4, 5, 6, 7 changed as above; no migration; approvals and db crates untouched.
- [x] Equality tests (CI): leave 60 employees × all types × 3 dates × 2 caps; EOS 40 employees incl. no contract,
      leavers, first-read setup; subjects 36 employees incl. broken manager chains; grants cached == uncached for every
      registry permission and 5 principals (incl. suspended + other tenant); role change applies next request + after a
      write in the same request; warm Typst memo == cold.
- [x] ci-gate green.
- [x] Before/after per endpoint from CI (40 and 400 employees).

## Evidence
- Local (Windows, no Docker): `cargo check` + `cargo clippy --tests -D warnings` on access, people, leave, eos,
  attendance, selfservice, today, payroll, documents, api → clean; `cargo test -p access --lib request_cache` 2/2,
  `cargo test -p documents --lib` 6/6 (incl. `a_warm_memo_gives_the_same_pdf_as_a_cold_one`).
- CI PR #385 head 78697f9f: **ci-gate pass** (run 49058453373). The new DB tests ran against PostgreSQL and passed:
  `batched_balances_equal_the_per_employee_balance`, `batched_liability_equals_the_per_employee_calculation`,
  `batched_subjects_equal_the_per_employee_subject`, `cached_checks_answer_exactly_what_uncached_checks_answer`,
  `a_role_change_applies_on_the_next_request_and_after_a_write_in_the_same_request` (+ the 3 unit tests). Every
  existing test passed too (reports, self-service, attendance, leave, payroll, letters, permission matrix).
- Bench: draft PR #386 (measurement only, `perf/T-0156-measure` = #385 + #372 + perf.yml variant), perf run
  49058462950. Release api of main a59101df (before) vs release api of T-0156 (after), same profile, same seeded
  database, 50 sequential calls per endpoint, T-0156 measured FIRST (main gets the warmer database → conservative).
  Response sizes equal for every JSON endpoint; the only differences are the audit list (it grows with the bench's own
  exports) and ±1 byte in xlsx files (zip timestamps — also on the untouched payroll xlsx).

**400 employees** (ms, median / p95; ubuntu 4 vCPU, PostgreSQL on the same runner):

| endpoint | main | T-0156 | speed-up |
|---|---:|---:|---:|
| reports/eos-liability/xlsx | 458.4 / 473.4 | 18.0 / 27.0 | 25.4× |
| reports/eos-liability | 454.8 / 479.1 | 14.9 / 20.6 | 30.5× |
| reports/leave/xlsx | 355.1 / 395.6 | 18.2 / 26.5 | 19.5× |
| reports/leave | 346.5 / 362.3 | 13.5 / 17.2 | 25.6× |
| reports/attendance | 295.2 / 308.2 | 22.8 / 33.6 | 13.0× |
| time/attendance/summary | 39.7 / 41.6 | 8.8 / 10.8 | 4.5× |
| employee: me/summary | 16.1 / 19.7 | 9.5 / 19.0 | 1.7× |
| employee: me/payslips/{run}/pdf | 11.9 / 13.7 | 11.4 / 12.3 | 1.0× |
| payroll/runs/{run}/payslips/{emp}/pdf | 10.6 / 11.1 | 11.5 / 15.0 | 0.9× |

Sum of medians over 85 endpoints: **2298.8 → 451.8 ms**.

**40 employees** (the demo company):

| endpoint | main | T-0156 | speed-up |
|---|---:|---:|---:|
| reports/eos-liability/xlsx | 28.0 / 38.6 | 5.9 / 6.6 | 4.8× |
| reports/eos-liability | 27.4 / 37.1 | 5.2 / 6.5 | 5.2× |
| reports/leave/xlsx | 24.6 / 32.8 | 5.7 / 6.1 | 4.3× |
| reports/leave | 22.6 / 31.4 | 4.4 / 4.9 | 5.1× |
| time/attendance/summary | 17.4 / 22.4 | 7.1 / 8.6 | 2.5× |
| reports/attendance | 17.2 / 21.4 | 7.5 / 13.3 | 2.3× |
| employee: me/summary | 10.4 / 11.6 | 6.6 / 11.8 | 1.6× |
| reports (catalog, many checks) | 4.0 / 4.6 | 2.6 / 2.8 | 1.6× |
| payslip PDFs | 8.6–8.8 | 8.8–9.3 | ~1.0× |

Sum of medians over 85 endpoints: **390.7 → 289.4 ms**. Other endpoints: within ±10 % (noise; one check per call).

Round trips (counted from the code, per call): leave report ≈ 7 × employees × balance types → 4; EOS liability
≈ 8 × employees + 2 writes → 6 (+ the wage read per legal entity, unchanged); attendance unit chains 3 × employees
with a unit → 3, summary scope filter 3 × employees → 3; grant reads: 1 per permission check → 1 per request.

What did NOT get faster: the payslip PDF (≈ 9–11 ms, the Typst compile itself; a warm memo did not move it — the
per-call `Library` build + layout dominate). Kept anyway because the connection is no longer held during the render.

Not tested: the grant cache under real concurrent requests on a live api (each request has its own scope by
construction, tested at unit level + DB level); me/summary pool pressure at many simultaneous users (7 connections
per call, pool 10); a Windows laptop run (Owner/QA).

## Log
- 2026-12-13 claude-backend: card created + claimed (orch brief, UPDATE 2026-12-13: build on main a59101df, item 5 in
  scope, no approvals crate, no migration).
- 2026-12-13 claude-backend: PR #385 (head 78697f9f) ci-gate pass; bench via draft #386 (40 + 400 employees); evidence
  filled, card → review. Session part of item 1 left out (Decision 2). Reviewers: claude-qa, claude-security
  (request_cache).
- 2026-12-13 claude-qa: APPROVE (fast lane) after a reviewer edit approved by orch: me/summary sections run one after the other again (up to 7 of 10 pool connections per request before). Main (#384) merged in, head c8504e99, ci-gate green, merged to main df58113e. #386 closed. Backlog q385-1 (fixed), q385-2..5. Review reports/reviews/2026-12-13_claude-qa_PR384_PR385_T-0158_T-0156.md. Card -> done.
- 2026-12-13 claude-security: request_cache sign-off — SAFE. tokio task-local made empty per request (innermost route_layer) and dropped with it; not inherited by tokio::spawn, worker jobs or body streams (no scope → uncached, old path); answers only the exact Principal (tenant+user+membership) and only inside a tx of that tenant; filled from the RLS tenant tx with `m.status='active'`; access-crate role/grant writes clear() it. Residual (not blocking): writes outside the access crate (demo.rs, offboarding) do not clear (= q385-2) and a revocation by ANOTHER request is seen from the next request on (s388-4).
