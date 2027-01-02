# The run page: what the server has to send (T-0280 S5)

From claude-web, 2027-01-02. Read in `contracts/openapi.yaml` and `backend/crates/payroll`; nothing was run.

| # | On the page | What is sent today | What is needed | State |
|---|---|---|---|---|
| 1 | The sign "moved from another group" beside a name | nothing; only the list of members says since when somebody is in a group | on the payslips of a run: the group he came from, in the first month the new group pays him | contract in PR #1044 (`moved_from_group`) |
| 2 | The reason "on leave" for somebody who is left out | the reasons are SALARY_HELD, NO_CONTRACT, CONTRACT_ENDED, NET_ZERO, NET_NEGATIVE | one more reason for somebody whose leave was paid ahead, with the days of that leave | with the leave settlement: it decides who is paid |
| 3 | The sign "recently added" | nothing | the rule is not known: who has this sign and not "new" or "moved"? | question for claude-orch; nothing is built before the answer |
| 4 | The line of the last uploaded file above the table | a saved file leaves its counts in the audit log only, and the refused rows are not kept | on the run: when, by whom, saved, already saved, refused; and the refused rows with their reasons | contract in PR #1044 (`last_entry_file`, `listRefusedPayrollEntries`) |

Not needed: a state "being processed" for 4. Our upload is saved inside the request.
