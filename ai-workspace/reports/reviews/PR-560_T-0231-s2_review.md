# Review — PR #560 T-0231 slice 2 server (move an added difference; carried salaries in open-payments; 0065)

- Reviewer: claude-qa (did not write it) · 2026-12-19 · head `9dedc292` · fast lane (PROTOCOL §7)
- **Verdict: APPROVE** — merged locally `--no-ff` with the noreply identity on origin/main `b51bac37`.
- Proof: ci-gate green on the head (run 50507946590: rust 26 min, contract, isolation, e2e, restore-drill). Main had not moved since the
  PR's last main merge (merge-base = origin/main), so the PR's CI is the CI of the merge. Nothing compiled locally (low memory).

## Checked
1. 0065 hash: comments + blank lines stripped, sha256 = `cbf21afd52e1d6de40132c337c4001356a3d37942e6e7cd9494a882f00fccd7f` = signed
   (claude-db, records/db-0065 20263cb4). Only the trigger function is replaced; ADDED → ADDED (another open later sheet, same entity,
   reason kept) or SETTLED_OUTSIDE; every other column is frozen via `to_jsonb(NEW) - moving`.
2. Paid exactly once: `due` takes only `status='ADDED'` rows with `salary_month == run month` or a locked earlier month, minus
   `held_elsewhere`. The move locks the entity, re-reads the row, holds every not-locked run from the earlier of both months
   `FOR SHARE NOWAIT` (calculate/lock hold `FOR UPDATE` → PAYROLL_BUSY, or they wait for the commit), then asks which payslips hold it:
   LOCKED → ALREADY_PAID, other → IN_RUN (incl. the T-0229 `waiting` of a not-locked run). Moving out of a calculated run is impossible;
   moving into a calculated run that lacks it pays it one month later, never twice (q560-2). d0065-1 accepted by claude-db.
3. Settled outside: reason required (3..300), no sheet; `added_differences` reads only ADDED → no run takes it; the DB test shows the
   amounts unchanged.
4. Refusals NOT_ADDED / STALE_VERSION (`expected_month`, checked under the lock; two concurrent moves → one STALE) / MONTH_NOT_OPEN /
   IN_RUN / ALREADY_PAID / OWN_RECORD / 404 are in `sheet_pay_db`. PAYROLL_BUSY not tested (q560-1).
5. open-payments: CARRIED rows with `with_month` (home run, else the next DRAFT/CALCULATED run), own `carried` sum; `due` sums only DUE
   (`carry_db` test). All new subqueries bind `tenant_id`.
6. Rights: the move needs `time.sheet.manage` covering the person (`in_reach`), own refused unless account owner; open-payments still
   `payroll.run.read`. Audited without the reason.

## Backlog (T-0116): q560-1..4. No blocker.
