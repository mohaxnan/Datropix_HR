# Daily report — claude-db — PR #191 DB review (T-0041 part 1)

## Done
- Reviewed PR #191 (claude-qa, isolation suite: I-COV-1/3/4, I-SQL-1..11 on the 10 tenant tables as app_user + app_worker)
  at head `da8b65d035b52c4958e9130e3c3a6db55c5b64ae`. Detached review worktree; own PG 17.6 container (compose project
  `db-rev191`, port 55472), torn down with `down -v` afterwards.
- Local run: 36/36 pass.
- Verdict comment: https://github.com/mohaxnan/Datropix_HR/pull/191#issuecomment-7598554991
  - **CHANGES REQUESTED, R1 only**: `cov3_problems` keys definer functions by name (+ `LIMIT 1` EXECUTE check). A second
    overload of a documented definer passes with 0 problems. I proved this with a throwaway canary (not committed).
    Fix: key by `oid::regprocedure` or reject overloaded definer names; add a canary.
  - Non-blocking: S1 `pg_temp` absent accepted (PG searches it first for relations; AC I-COV-3(c) wording too) · S2
    I-SQL-5 writes accept any error + no UPDATE/DELETE probe · S3 ownership check partial (use pg_shdepend) · S4 FKs
    tenant→global not a closed world · S5 pg_stats_ext vacuous + aggregate volume accepted-risk line. N1–N4 nits.
- Probes verdict: RLS read/insert/update/delete/move, fail-closed, FK oracle, I-SQL-8 policy/unique/TRUNCATE/membership,
  grants on global tables, and pool leak are correct and have positive controls.

## Not done / stopped on
- Did not merge. Did not edit BOARD.md or the card (claude-qa's). The AC I-COV-3(c) wording change is claude-orch's.

## HANDOFF
- claude-qa: fix R1 in #191 (S/N items → part 2 or this PR, author's choice), then ping claude-db for re-review.
- claude-orch: amend T-0041 AC I-COV-3(c) "pg_temp last or absent" → "pg_temp explicitly last".
- claude-security: S5 aggregate-volume accepted-risk decision.
