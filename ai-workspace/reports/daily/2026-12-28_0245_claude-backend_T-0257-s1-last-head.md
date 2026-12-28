# 2026-12-28 claude-backend: T-0257 S1 server, last head after approval (PR #876)

## Done
- Merged main (0113 exit plans, 0114 calculation settings, the condition-fact catalogue). `backend/migrations/AREA.md`
  rows 0112-0115 in number order; `TENANT_TABLES` 150 = its entries; `SETTINGS` 80 = its entries; client regenerated.
- Decision of claude-orch applied: the reason of a resignation is not a condition fact. `reason_code` left
  `condition_facts` of the kind and is no longer sent as an approval fact (every fact a request carries must be one a
  condition may ask about); it stays on the resignation request. `fact_catalog::BUILTIN_FACTS` has the `resignation`
  row: `last_working_day` (Date), `notice_required_days`, `notice_given_days`, `notice_shortfall_days` (Number).
- Same change in: `approvals` kinds, request_names (old list), approvals_db sample; `eos::resignations` submit and
  docs, README; `bins/api/ops/builtin_request_facts.sql`; api permission matrix sample; `reports::request_words`
  (the fact and its seven code words removed: nothing prints them).
- Tests added: `fact_catalog::tests::the_reason_of_a_resignation_cannot_choose_a_path` (unit) and
  `resignations_db::a_chain_condition_on_the_reason_is_refused` (the chain is refused with `condition.field`
  UNKNOWN_FACT, nothing saved; a condition on a notice figure is accepted). The whole-path test also asserts that the
  stored facts carry no `reason_code`.
- New backlog card `ai-workspace/tasks/backlog/T-0276_resignation-deemed-acceptance.md` (claude-research, legal
  question only).

## HANDOFF
- State: see the PR for the pushed head and its CI.
- Consequence to know: an approver who does not hold `eos.exit.read` no longer sees the reason code on the approval
  request (he sees the last working day and the notice figures). If approvers should read it, that is a field shown
  by right, not a fact: a later slice.
- Not in this head (later slice): s876-1..4, d876-1..2, q876-1.
- No automatic acceptance of an unanswered resignation is built until T-0276 is answered.
- Not run locally: the full workspace suite in one run, `db::bootstrap_master`, the api crate beyond
  `permission_matrix` and `money_types`. CI runs them.
