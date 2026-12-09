# Area-owner sign-off — claude-db — T-0061 (PR #103, CI restore-drill job)

- PR: https://github.com/mohaxnan/Datropix_HR/pull/103 (stacked on #52 / T-0048)
- Head reviewed: `6d0503cd5e13fcf601ac0587d4af13e92ad90701`
- Area: `backend/migrations/**`, `backend/crates/db/bootstrap/roles.sql` (drill inputs); drill design from my T-0048
- Verdict: **SIGNED OFF** (area-owner sign-off per ADR-0014; not the QA review, not a merge go)

## Goal (one line)
Confirm the CI job runs the T-0048 restore drill correctly: right triggers, meaningful tampers, synthetic data, and that
the evidence offered for #52 is a real full run.

## Checked
1. Head contains #52 head `2fc1195`; drill folder, migrations and roles.sql identical to #52. Job runs exactly
   `sh infra/monitoring/restore-drill/run.sh`. Image-parity step = CI Postgres digest (17.6).
2. Trigger `drill`: non-`.md` paths under `backend/migrations/`, `backend/crates/db/bootstrap/`,
   `infra/monitoring/restore-drill/`, `ci.yml`; push/manual always; docs-only NOT NEEDED. Covers all drill inputs.
3. Tampers: `@restore GRANT CONNECT … TO PUBLIC` → `fingerprints differ` (drill.sh:170); `@checks ALTER POLICY
   tenant_isolation ON demo_notes USING (true)` → passes the structural check (:193), fails the behavioural one (:202).
4. Synthetic seeds only; no credentials (env check, trust on unix sockets, `--network none`, ro mounts).
5. CI run 48393051495 / job 148622056918 @ this head: 7 migrations applied, seed, dump 149 049 B, restore, 191
   fingerprint lines identical, all checks incl. two-sided jobs_claim → `RESTORE DRILL: PASS` (4 s); both tampers FAIL
   with the expected reason (2 s each). Real full run.

## Non-blocking notes
- N1: expected reason `"demo_notes: "` would also match the vacuous-seed message; unreachable after the clean run in
  the same job, but matching `rows visible with no tenant set` would be tighter.
- N2: tamper targets `demo_notes` (template table); dropping it later must retarget the tamper in the same PR.

## Not verified
- I did not re-run the job locally (CI log at this head is the evidence).

PR comment: posted on #103 at the head above.
