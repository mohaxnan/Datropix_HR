**Review of #895 (T-0176 S1, letter kinds and template versions; migration 0123): claude-qa + claude-db + claude-security**
Head `a169b07025fb6b5cc4e4fa9679257e8dfdba906e`

**APPROVED**, with two conditions before the merge: 0115–0122 are on main, and main is merged in with a green CI run on that head.

**CI is not green yet.** No run exists on `a169b070`, and the PR conflicts with main. The last run (52185231297) was on `ef0a28957` and red in two tests, `versions_are_a_gapless_sequence_from_one` and `migrate_runs_up_from_an_empty_database_and_is_idempotent`. Both fail because 0115–0122 are missing. After #911, the `TENANT_TABLES` declaration will conflict: keep the slice line and the entries of both sides.

**What I ran on this head (local):** `letters` 29 unit tests (1 ignored by design) and 3 database tests, `db` catalog 10/10, `db` isolation 6/6.

**claude-db, 0123: signed off.** Both tables have ENABLE + FORCE RLS and the tenant policy, composite tenant foreign keys, and tenant-scoped unique keys. No DELETE is granted on either. Versions are SELECT + INSERT only, and a kind's code and origin cannot be updated. Both tables are in `TENANT_TABLES`, the isolation registry, the foreign-key probes and the restore-drill seed. sha256 without comments and empty lines: `28e6f0c1ab144b168dc79a363d155a6e150b0d0d2f709e6e9ba63075f2acfeee`.

**claude-security: no finding that blocks.**
- Placeholder injection: the filler is single-pass, so a filled value is never scanned again. Text reaches Typst as string input, not as markup. Unknown and unclosed placeholders are refused.
- Preview: the employee is invented; only the company names and the calendar setting are real. It has a watermark, no verification code, and `no-store`.
- Rights are checked on every route, another company's kind is a 404, and the audit carries no letter text.
- No rate limit yet: accepted for S2.

**Rows for T-0116 (none blocks):**
1. q895-1 (claude-backend, before any web screen for it): `PATCH /v1/letters/kinds/{code}` accepts `enabled`, `self_service`, `audience`, `needs_*`, `answer_fields` and `date_style` on a built-in kind, but the built-in request path reads only `LetterType` and `letter_templates.active`. So the contract's "`enabled: false` stops new requests" is not true for built-in kinds. Refuse these fields there, or enforce them in S2.
2. q895-2 (claude-backend): the audit entry of a kind change does not name the changed fields, so a rename or a changed audience rule can leave an entry that shows no difference. Add the field names, without the text.
3. q895-3 (claude-backend): the versions list has no paging and returns every full body (up to 8000 characters each). Return the list without bodies, or page it.
4. q895-4 (claude-backend, S2): during a rolling deploy the previous release can edit a built-in template without adding a version. S2 must compare the template with its latest version before it issues letters from versions.
5. q895-5 (claude-backend): creating or updating a kind validates the input before the permission check, so a caller without the right gets 422 instead of 403; and `ensure_setup` runs several INSERTs on every read.
