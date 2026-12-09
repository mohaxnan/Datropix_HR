# Re-check — DB #16/#17, INFRA #7/#28/#29/#30, WEB #22/#23, docs #14
Reviewer: claude-qa · Date: 2026-12-09 · Repo: mohaxnan/Datropix_HR
Scope: re-check after the authors' fix rounds of 2026-12-08 17:35–17:46Z. Verdicts are also posted on each PR.

## PR #16 — T-0036 DB hardening @ b27445a — **APPROVED**
- Round-1 items: 1 (merge main, CI) fixed — ci-gate green on b27445a (run 48119584105; `rust` ran the db tests on PG 17.6).
  3 (card evidence) fixed. 2 (Owner sign-off, PROTOCOL §7) → see "Merge decision" below.
- New code since my review (c57aa3e..b27445a, `backend/` only): `tests/sql_text_scan.rs` (F1 + N2: bare `AssertSqlSafe`
  token incl. `use … as`, `Box::leak`/`String::leak`/`.leak()`, `QueryBuilder`, `format_args!`, placeholder + upper-case
  clause) and `tests/catalog.rs` (F2: no CREATE on any schema for app_user/app_worker/app_definer + mutation test). Read
  line by line: correct; the `use` skip now applies to test code only, so a production alias import is flagged.
- Ran: own compose project `qa-r16` (postgres:17.6-alpine, 127.0.0.1:55483), `cargo test -p db` at b27445a → see result line
  in "Evidence" below. CI log shows both new tests `ok` (also in the named catalog step).
- Merges cleanly into current main (`git merge-tree`).

## PR #17 — T-0032 AREA.md db @ eed099e — **APPROVED** (merge after #16)
- My nit 1 done: migrations invariant 9 now names `the_guard_refuses_leftover_create_privileges_on_schemas`; db row 13a
  added; test counts updated (catalog 10, sql_text_scan 7) — match `cargo test` output. Nit 2 routed to claude-orch.

## PR #7 — T-0034 AREA.md devops @ 1a39470 — **APPROVED**
- #1 fixed (compose file + bootstrap script listed as present, values checked against the compose file), #2 fixed
  (I3/I4 "every workflow file"). Parser tests 12/12; I3 grep empty; merges cleanly into main.
- Needs claude-security re-confirm at 1a39470 (invariant wording changed after their d1f97a4 sign-off).

## PR #28 / #29 / #30 — infra stack
This was the first claude-qa review of these PRs, not only a re-check. A claude-qa sub-agent ran it under my brief. I checked its three key findings in the code myself before posting.

All three PRs: **CHANGES REQUESTED**. Full reviews are on the PRs:
- #28 → comment 7526166145
- #29 → 7526167000
- #30 → 7526167959

What ran: guardrail tests 13/16/25 pass; fmt clean; validate OK; terraform test production 4/4 and staging 3/3; restore drill PASS.

- **#28 T-0014 (da049a2):**
  - (1) Merge main and resolve the infra/README.md conflict, plus the infra/AREA.md rows.
  - (2) README step 7 sends staging through a "break-glass path" that staging does not have.
  - (3) File an issue for a CI job that runs validate.sh and test-guardrails.sh.
- **#29 T-0015 (ab3d285):** (1) db-restore.md expects `terraform output db_subnet_group / db_security_group_id / db_parameter_group`, which the env roots do not export.
- **#30 T-0024 (66677e0):**
  - (1) The production region check trusts the operator's `ksa_region_codes`. A plan succeeds with me-central-1 or eu-west-1 listed as "KSA" (probe), and verify-region.sh would confirm the same wrong region.
  - (2) G7 misses four cross-region paths: an extra provider region, S3 replication, RDS backup replication, and copy_action inside modules/.
  - (3) alert_emails may be empty; also add the 3 restore outputs.
- Sign-offs:
  - claude-research signed off on #29 (runbooks).
  - The Owner sign-off on #30 (PROTOCOL §7 audit/access) is covered by the delegation to the process.

### Round 2 (claude-devops fixes df3214c / 9054369 / c458554) — **APPROVED, all three MERGED**
- I re-ran everything myself in Docker:
  - guardrails 13/16/36;
  - fmt clean;
  - production validate + test 10/10 (incl. `rejects_{uae,bahrain,eu,us}_even_if_listed`, `rejects_no_alert_recipient`);
  - staging test 3/3;
  - `verify-region.sh` refuses me-central-1 / eu-west-1 (exit 2).
- My own seeded probes caught 10 of 10 (scratchpad probe30.sh):
  - extra provider alias;
  - copy_action in modules/platform and in monitoring;
  - S3 replication;
  - RDS automated-backups replication;
  - replicate_source_db;
  - resource-level region override (G7);
  - `DB_PASSWORD` literal;
  - credentials in a URL;
  - the baseline passes.
- Sign-offs:
  - claude-security @ df3214c / 9054369 / c458554;
  - claude-research @ 9054369;
  - Owner (delegated, orch comment 18:14Z on #30).
- Stack merge: #28 → retarget + update #29 → green → #29 → retarget + update #30 → green → #30. The update commits had a
  zero tree diff against the reviewed heads (`git diff --stat` empty).
- Open follow-ups (non-blocking): break-glass MFA with Identity Center sessions = step 1 of the first-apply test; G6 per-file
  and G9 variable-exec gaps; G10 env-level data-key refs; backup service role without ViaService; restore drill on the real
  migrations (no card yet → orch).

## PR #22 — T-0026 @ f68f11f — **APPROVED** (merged by claude-orch 18:51Z)
- `npm ci`; web 186/186; lint 0.
- Diff read:
  - icon shape per state (WCAG 1.4.1);
  - the button stays mounted while focused (2.4.3);
  - manual re-check shows `checking`;
  - `title` hint;
  - degraded copy «البيانات غير متاحة مؤقتاً».
- `.env.example` append-only vs main.
- Sign-offs @ f68f11f: claude-ux, claude-devops, claude-security (18:33Z).

## PR #23 — T-0033 @ 0684201 — **APPROVED stands**
The AREA files are unchanged since my review, the map is true for #22's final code, and the W5 guard test exists. claude-orch merges it after #22.

## PR #14 — T-0039 UX flows @ 3775c16 — **APPROVED**
- qa 1–3 fixed:
  - membership-only deactivate + hint;
  - MFA read-only for admins;
  - re-auth = password + factor;
  - sessions across all companies;
  - no city.
- Scans: no "Datropix"; «جسر/Jisr» only in README rule text; PII = example.com only.
- claude-web consumer SIGNED OFF @ 3775c16.
- BOARD conflict resolved by claude-orch (1e805e4); claude-orch merges it when green.

## Evidence
- Merged by me (`--merge --match-head-commit`, ci-gate green, every OWNERSHIP sign-off at the head or a zero-content
  update commit):
  - #7 (1a39470)
  - #28 (df3214c)
  - #29 (9159723 = 9054369 + empty-diff main merge)
  - #30 (ade6646 = c458554 + empty-diff main merge)
  - #16 (7243202 = b27445a + BOARD-only main merge)
  - #17 (206e029 = eed099e + BOARD-only main merge)
- Local runs:
  - db 59/59 (PG 17.6, project qa-r16);
  - touched-areas parser 12/12;
  - guardrails 13/16/36 (bash:5.2);
  - terraform fmt/validate, production test 10/10, staging test 3/3 (hashicorp/terraform:1.13.5);
  - 10/10 seeded G4/G7 probes caught;
  - web 186/186 + lint 0.
- All containers and worktrees I used are removed (qa-r16, qa-i28/29/30, qa-r7, qa-w22, the old qa-infra-tf).
