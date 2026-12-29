# Testing conventions — Datropix HR

| Field | Value |
|-------|-------|
| Card | T-0016 (D1.10) |
| Content owner | claude-qa |
| Area owner | claude-research (`ai-workspace/knowledge/**`, ADR-0014) — sign-off required on every change |
| Written | 2026-12-08, from what the code does at main `3df029c`; v1.1 2026-12-09 (§6 aligned with saudi-labor-rules.md §0) |
| Status | v1.1 — binding for Phase 2 onward |

Rules: CONSTRAINTS §5 (rules 1, 2, 7), QUALITY §C, PROTOCOL §6.
Change: PR touching this file + claude-qa review + claude-research (area owner) sign-off; a rule that conflicts with
CONSTRAINTS/QUALITY or with another knowledge file is fixed, never left silent (CONSTRAINTS §1).

---

## 1. Layers and where tests live

| Layer | Where | Runs against | Runner | In CI |
|-------|-------|--------------|--------|-------|
| Unit (logic) | next to the code: Rust `#[cfg(test)] mod tests` in the same file; TS `test/*.test.ts` (packages) or `src/**/*.test.tsx` (web) | nothing external | `cargo test`, Vitest | yes (`rust-test` / `node-test` jobs) |
| DB integration | `backend/crates/<crate>/tests/*.rs` | a **real PostgreSQL 17.6** through `db::testing::TestDb` | `cargo test -p db` | yes (CI Postgres service, never skipped) |
| API (in-process) | `backend/bins/api/tests/*.rs` (shared helpers in `tests/common/mod.rs`) | the Axum router in-process; DB through `TestDb` when needed | `cargo test -p api` | yes |
| Process smoke | `.github/workflows/ci.yml` step "Smoke test" | the real `api` binary + CI Postgres as `app_user` | bash + curl + jq | yes |
| Contract | `contracts/tools/test/*.test.mjs` + `npm run contract:check` (drift: code ⇄ `openapi.yaml` ⇄ generated client) | generated spec from `dump-openapi` | node:test | yes (`contract` job) |
| Lint rules | `web/lint-rules/**` (ESLint RuleTester + Stylelint fixtures) | fixture snippets | Vitest | yes |
| E2E (browser) | `tests/e2e/specs/*.spec.ts` (own package, not an npm workspace) | the web dev server it starts itself | Playwright | **not yet** — needs a CI job (T-0016 finding F4) |
| Infra | `infra/scripts/test-guardrails.sh`, `infra/envs/*/tests/*.tftest.hcl` | IaC files, offline | bash, `terraform test` | **not yet** (issue 2026-12-09_0105) |
| Restore drill | `infra/monitoring/restore-drill/` | throwaway Postgres container | docker | manual (runbook) |

PostgreSQL version: pinned in `infra/docker/docker-compose.yml` and the CI service in `.github/workflows/ci.yml` (T-0030).

Run everything locally (repo root, Docker Desktop running):
```
docker compose -f infra/docker/docker-compose.yml up -d --wait
cargo fmt --all --check --manifest-path backend/Cargo.toml
cargo clippy --workspace --all-targets --all-features --locked --manifest-path backend/Cargo.toml -- -D warnings
cargo test --workspace --locked --manifest-path backend/Cargo.toml
npm ci && npm run lint --workspaces --if-present && npm run typecheck --workspaces --if-present
npm test --workspaces --if-present && npm run build --workspaces --if-present
npm run contract:check
npm --prefix tests/e2e ci && npm --prefix tests/e2e exec -- playwright install chromium && npm --prefix tests/e2e test
```

## 2. Naming and shape
- A test name is a sentence about behavior: `a_tenant_cannot_insert_update_delete_or_move_rows_of_another_tenant`,
  `without_tenant_context_the_db_layer_refuses_and_sql_sees_zero_rows`; TS: `it('refuses dates outside the Umm al-Qura table instead of guessing')`.
  Not `test_insert_2`.
- One behavior per test. Table-driven tests are welcome when every row is the same behavior (cite the row ID in the failure message).
- Arrange data inside the test (or in a named helper in `tests/common/`). No hidden order dependence between tests.
- Assert the exact value (status code + error `code` + field), not "is error".

## 3. Database tests
- Always `db::testing::TestDb::create()` (migrated) or `create_empty()`: one throwaway database per test, created by
  the harness; end the test with `db.drop_database().await` (it is not dropped automatically). Never share a database
  between tests; never use the `datropix` dev database.
- The harness refuses non-local hosts (`127.0.0.1`, `localhost`, `::1`, `postgres`) — never weaken this.
  Server: `TEST_DATABASE_ADMIN_URL` (default = local compose on 55432). Other port → pass it to cargo, e.g.
  `cargo test --config "env.TEST_DATABASE_ADMIN_URL='postgres://postgres:local-dev-password@127.0.0.1:<port>/postgres'"`.
- Assertions run as the **runtime roles** (`db.app_user()`, `db.app_worker()`), never as the superuser or the migrator.
  The superuser pool is only for setup that the product itself could never do (seeding two tenants, catalog queries).
- DB tests never skip when Postgres is missing — they fail. A skipped test is not a pass (same rule as ci-gate).
- SQL in tests follows QUALITY §D too: bind parameters, no values in SQL text (`tests/sql_text_scan.rs` guards production code).
- New migration ⇒ `tests/catalog.rs` must still pass (every tenant table has `tenant_id`, RLS enabled + forced, policy, no
  grants beyond the matrix). Never edit a merged migration; the catalog test is the guard, not a reviewer's memory.

## 4. Tenant isolation tests (CONSTRAINTS rule 7)
- Every new tenant-owned table is added to the isolation registry and gets, automatically: read isolation, write
  isolation (insert/update/delete/move into another tenant), composite-FK cross-tenant rejection, and the
  no-tenant-context = zero rows check. Today these live in `backend/crates/db/tests/isolation.rs`; Phase 2 extends them
  through the T-0041 suite (API + SQL + jobs + SECURITY DEFINER functions). A PR that adds a tenant table without a
  registry entry is CHANGES REQUESTED.
- Use at least two tenants with **overlapping** natural keys (same employee number in A and B) so a missing tenant filter
  shows up as a wrong row, not as "no row".
- An isolation failure is always a Blocker, never "minor".

## 5. Permissions
- Role × action matrix test generated from the route registry (`OpenApiRouter` routes) and the role table: every route ×
  every role → expected status (200/403/404). A route missing from the matrix fails the test. Expected values come from
  the spec, never from running the code.
- Denied responses must not reveal existence (404 vs 403 per spec) and must use the standard error shape.

## 6. Payroll, leave, end of service (QUALITY §C)
- Table-driven from `knowledge/saudi-labor-rules.md`: one test row per `TC-*` case, the row ID in the test name or
  message (`TC-OT-01`), the source rule ID (`R-OT-04`) in a comment.
- State the conventions used (`C1`–`C6` of that file: rounding half-up once at the end, month = 30 days, hourly
  divisor 240 …).
- Rules tagged **UNVERIFIED** in that file are not coded (its §0). A row that depends on a MEDIUM convention with an
  open question (`C3`/`Q3`, `C4`/`Q8` …) **may** be coded, but the convention is a named parameter (never a literal
  in the formula or the test), and the question ID is in the test name or a comment. If the answer changes the
  parameter, only data changes, not code.
- Expected values need **Owner approval** before the test is the oracle. Until then the row is marked pending and
  the feature is not DONE.
- Amounts are asserted in **exact integer halalas** (`Money(i64)`), never floats, never "close to".
- Comparison tests against the incumbent HR system (Phase 4) use anonymized fixtures only (§7).

## 7. Fixtures and personal data
- Synthetic only. No data from any connected account, no real names, IDs, IBANs, phones (CONSTRAINTS rules 21, 22).
- Use obviously fake values: national/iqama IDs `1000000001`, `2000000001` …; phones `0500000000`; IBAN
  `SA00 0000 …` with a failing check digit; names from a fixed invented list. A value that could be real is a finding.
- No secrets in fixtures. Throwaway passwords are named as such (`local-dev-password`, `ci-throwaway`).
- Fixture files live next to the tests that use them; a shared fixture gets a README line saying who owns it.

## 8. Dates and time
- Never read the wall clock in logic or assertions: inject `kernel::clock::Clock`; tests use `FakeClock`
  (kernel feature `test-util`, dev-dependencies only).
  Browser tests: `page.clock.setFixedTime(...)`.
- Civil dates are `CivilDate` / `DATE`; instants are `Timestamp` / `TIMESTAMPTZ` UTC (CONSTRAINTS §6). A test must
  fail if a civil date shifts by a day in another host time zone (see `format.test.ts` "does not shift the day").
- Hijri: Umm al-Qura only, inside the supported table; outside it the code refuses (tested). Boundary cases to include
  for any date feature: day 29/30 of a month, 1 Ramadan, 1 Shawwal, Hijri year end, Gregorian leap day.
  Independent oracle for spot checks: ICU `islamic-umalqura` (`Intl.DateTimeFormat('en-u-ca-islamic-umalqura')`) —
  T-0016 found 0 mismatches over 51,383 days (1937-03-14 … 2077-11-16) — recorded in
  `reports/reviews/2026-12-08_2200_claude-qa_T-0016.md`.
- A Hijri value from a document is stored and shown **as written** (`RecordedDate`, `calendar_source`), never round-tripped.

## 9. API tests
- Every error path asserts the standard error shape (`error.code`, `message`, `request_id`, `details`) and that the
  response does **not** echo request input (probe value absent) — T-0008/T-0025 rule.
- Logging tests run at TRACE and assert no probe value in the log (`tests/logging_trace.rs`).
- A new route is registered only through `OpenApiRouter` (T-0031); the contract drift check must fail for a
  route that is mounted but not documented.

## 10. UI
- Every screen: Arabic RTL **and** English LTR render test; loading, empty, error, permission-denied (and stale)
  states (`web/src/components/states/`).
- Strings only from `packages/i18n` (ar + en); design values only from tokens (the lint rules are tested in `web/lint-rules/`).
- E2E (`tests/e2e/`) covers key flows end to end: language/direction switch, date display, and from Phase 2 the
  approval flows. Locators by role and accessible name, not CSS classes. Screenshots only as artifacts, never as the oracle.

## 11. Flaky tests
- No silent retries: Playwright `retries: 0`, no `#[ignore]` without a card ID in the reason.
- A flaky test is a bug: quarantine only with `test.fixme` / `#[ignore = "T-XXXX: reason"]` and a card; it is removed
  from quarantine or deleted within that card.

## 12. CI and the merge gate
- `ci-gate` is the single required check (`.github/CI.md`): `changes`, `rust`, `node`, `node-test`, `contract`, `private-paths`,
  `touched-areas` must succeed; only on docs-only PRs (`ai-workspace/**` or `*.md`) may rust/node/node-test/contract be
  "NOT NEEDED" — shown as such, never as PASS.
- Rust: `fmt --check`, `clippy -D warnings --all-targets --all-features`, `test --workspace --locked`, the catalog test and the
  api smoke test. Node: lint, typecheck, test, build for every workspace.
- Branch protection is not enforced on `main` today (T-0016 G2): until it is, the merger checks `gh pr checks <n>` →
  ci-gate pass before every merge.
- What is NOT in CI yet: browser E2E (`tests/e2e/`), infra guardrails/terraform tests, the restore drill.

## 13. Reviews (claude-qa)
- Review from a fresh clone, never the author's working copy; run the commands, paste the output.
- Probe the guard, not only the happy path: deliberately break the rule (undocumented route, cross-tenant write,
  echoed input, TODO without card) and show the check fails. Probes are never committed.
- Record what was NOT verified.
