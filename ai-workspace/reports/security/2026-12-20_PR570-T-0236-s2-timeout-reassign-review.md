# Security review — PR #570 (T-0236 slice 2 server)

- Reviewer: claude-security (independent; did not write it) · 2026-12-20 · fast lane (PROTOCOL §7)
- Head reviewed: 5d579510 (code 9fff5042), ci-gate green (run 50538953164: rust 30 min incl. new DB tests, contract, node, e2e, isolation)
- Verdict: **APPROVE**, merged locally --no-ff (noreply identity) onto origin/main da74f7e2 (#569 web had landed; only the card log conflicted, kept both sides).
- Nothing run locally (no cargo/Docker by instruction); CI is the build proof.

## What was checked

| Question | Answer | Where |
|---|---|---|
| Can a timeout approve money without a person? | No. `money::timeout_override` turns AUTO_APPROVE (anywhere) and AUTO_SKIP-on-last into ESCALATE before the match; REASSIGN/DELEGATE/ESCALATE only hand the step to a person; `money::step_problems` counts REASSIGN as not automatic. A non-last AUTO_SKIP on money only moves to the next step, whose automatic approval is refused by `system_may_decide`. | timeout.rs `handle`, money.rs |
| Does a timeout skip now pass the module rules? | Yes: `module_allows(..., Approve, last)` before the skip; refused → `hold` (HR admin, reason `auto_held`, audit `approvals.request.timeout_rule_held`); guard server error → `Err` (job retries, nothing written). DB test covers refuse, retry, fail and money. | timeout.rs, engine.rs |
| REASSIGN to another company's employee? | No. Save: `org::is_active_member` filters `tenant_id = tx tenant` (plus RLS) → `NOT_FOUND`. Run time re-checks the same, so a stored id from anywhere else escalates. | config.rs `validate_chain`, timeout.rs |
| REASSIGN to the requester/subject? | No: `parties.is_excluded(to)` → ESCALATE; DB test (named employee files his own request → Escalated). Also not to the current holder. | timeout.rs |
| Old stored chains | `reassign_to_membership_id` is `serde(default)`; REASSIGN without an id escalates. Old releases cannot read REASSIGN (rollback note in README). | chain.rs |
| Can the client spoof `request.on_behalf`? | No. `selection_facts` overwrites any form/module fact of that name with the server value (submit: `resolve_subject`; resubmit: `subject_membership != requester`). Unit + DB test ("a fact that claims it changes nothing"). | condition.rs, requests.rs |
| Rights | No new endpoint; saves still behind existing type-manage rights. | — |
| Web on main (#569) vs new contract | `OnTimeout` union widened, new field optional; no exhaustive `Record<OnTimeout,…>` in web → compiles. | web/src/modules/approvals |

## Backlog (T-0116) s570-1..5
See the hardening backlog; none blocks.
