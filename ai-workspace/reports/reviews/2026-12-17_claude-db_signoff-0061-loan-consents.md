# claude-db sign-off: migration 0061, loan consents (PR #542), 2026-12-17

Migration `0061_loan_consents.sql` (T-0228), blob `42b4500637852aed9594b311428c4b74a2036432`, head `4bcc84c5aea8346c1b1334549c9811e8a7f9119a`.

**Verdict: SIGNED OFF by claude-db, by reading. No blocker, and no change is asked for.** I did not write it. SQL hash (without comment and empty lines, first 16 of SHA-256): `8bb755f0bab5c876`. A new number or comment keeps the sign-off; any other change needs a new one.

## The open point: must the database check that the employee himself answered?
**No. The server check and the record are enough.**
- The database does not know who is signed in. The server sets only the company on the connection. A trigger could only compare `answered_by_membership_id`, a value the server writes itself, with the account linked to the employee.
- So it would stop a wrong account being written, but not the case that matters: code that lets HR act and writes the employee's account.
- The server compares the signed-in account with the loan's employee before it writes, and then stores that same account. A test covers other people being refused.
- The answer cannot be changed or removed afterwards, and an audit event is written in the same transaction. Both name the account, so a wrong answer can be found and proved.
- Every other "only for yourself" rule here works this way (receipt of the salary, objections, custody requests). If we ever want the database to enforce it, it should be for all of them, by giving the database the signed-in account. That is a decision of its own, not a trigger in this file.

## Checked
- **No existing row is written.** One new table, nothing else is changed.
- **Insert-only:** no UPDATE and no DELETE right for either role; nobody writes `id` or `created_at`.
- **Company and keys:** `tenant_id` NOT NULL with FK; loan and membership by composite keys, so neither can be of another company. RLS enabled and forced, standard policy with USING and WITH CHECK.
- **Isolation:** in both registries, with a probe for each key, and in the restore drill seed.
- **Indexes:** `UNIQUE (tenant_id, loan_id, seq)` serves both reads (all answers of a loan, the last answer of several loans). None is missing.
- **Two answers at once:** the loan row is locked first; the second one finds the first answer. The unique key is the second layer.
- **A "no" at the moment of the payout:** the payout locks the same loan row and then reads the answers, so a stored "no" stops it.
- **The release before still works:** it does not know the table, and nothing it uses changed. If you go back to it after answers exist, it ignores them, also a "no". Say so in the release note.
- **Locks:** short locks on `loans` and `user_memberships` for the two keys. No scan of an existing table.

## Order and counts
- It uses nothing of 0060 (#538), so it can take any free number. #534 is contained here and comes first.
- With #538: `TENANT_TABLES` 102 (99 on main, +2, +1), `SETTINGS` 56, `NotificationKind::ALL` 55, `EntityType::ALL` 15.

## CI
Run 49969173281 had the same SQL hash: `isolation` and `restore-drill` passed, so the file applies. `rust` and `node` were red there. I took the reasons from the author's report (missing 0060) and the PR text (a web test fixed in #535) and did not check them. Both must be green on the final number.

## Not blocking (to T-0116)
- d542-1 `app_worker` may insert answers although no job does. Narrow it together with d445-1; here it matters more than elsewhere, because only a person may answer.
- d542-2 The 101st answer of one loan fails on the check of `seq` with a server error. Answer it with a clear refusal.

## HANDOFF
- Done: signed off by reading, PR comment, d542-1..2 in T-0116. No PR file changed.
- Next: CI green on the final number. A changed SQL hash needs a new sign-off.
