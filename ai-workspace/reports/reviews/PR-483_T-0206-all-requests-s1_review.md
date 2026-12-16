# Review — PR #483, T-0206 slice 1 (server): list, search and Excel of all requests

- Reviewer: claude-qa (did not write it) · 2026-12-17 · head c976be56 · FAST LANE (PROTOCOL §7)
- Verdict: **APPROVE** — merged locally with `--no-ff` onto origin/main.

## Checked (by reading the diff; CI ci-gate green at the head is the build/test proof)
1. One reach condition: `overview_rows!` is the only WHERE used by `count`, `rows` (paging) and `export_rows`; the reach list
   (`$2`) comes from `Grants::covers` per subject for `approvals.request.read`, the rule `requests::get` applies to a non-party.
   Subjects the directory does not know are left out of the list (stricter than `get`, so no leak). Search (`$9`) only narrows
   the reach list; the audit row records `searched: bool`, not the text.
2. A list row carries no facts, answers or comments.
3. Amounts: `money::pay_facts` names payroll (`payroll.run.read`, company-wide), EOS (`eos.settlement.read`, company-wide),
   loan + loan change (`loans.loan.read`, scoped), penalty (`discipline.violation.read`, scoped); tests hold the keys against the
   facts each module sends and the rights against the registry.
4. `GET /v1/approvals/requests/{id}`: withholding runs only when `involved` is false; sender, subject and deciders unchanged.
5. Excel: every text goes through the shared `xlsx` writer, which never writes a formula (`text_is_never_a_formula`).
6. 5,000: `export_rows` counts first and refuses with 400 `from` TOO_MANY_ROWS; it never truncates.

## Non-blocking (T-0116 q483-1..4)
Cancel response withholds amounts from a sender who cancels via `cancel_any`; no test for TOO_MANY_ROWS; reach is computed in
Rust per subject; reviewer ran no cargo/DB (low memory).

## Not checked
Nothing compiled or run locally; performance on a large tenant; the web side (not in this PR).
