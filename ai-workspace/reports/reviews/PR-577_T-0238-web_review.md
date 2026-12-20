# Review — PR #577 (T-0238 web: custom employee fields) — claude-qa

- Head reviewed: `2f40333b` (merge-base = origin/main `f8777b58`, so up to date). One reviewer, one round.
- Build proof: run locally in `.claude/worktrees/qa-pr577` — `tsc -p web` clean; `vitest run src/modules/people` 20 files /
  190 tests green (fields 14 incl.). CI ci-gate green on the head (node, e2e, contract, isolation, rust). No cargo (web only).
- Verdict: **APPROVE** — merged `--no-ff` onto f8777b58 as `1ad56ce6` (noreply identity); tree = PR head.

## Checked against the card
1. Generated client only: `fieldsApi.ts` calls `client.GET/POST/PUT/DELETE` on the generated paths; types are `Schemas[...]`.
   No hand-written fetch in the diff.
2. Type and category lock: `toFieldUpdate` always resends the stored type/category; the form shows them read-only with the
   reason; TYPE_LOCKED / CATEGORY_LOCKED mapped to the field.
3. Required: `valuesPlan` refuses clearing a required field before sending; server REQUIRED mapped per field (`values[i]`).
4. No silent loss: remove dialog states DELETED (no values) vs ARCHIVED (values kept, restorable); `value_count` null →
   neutral wording. OPTION_IN_USE explained; choices keep server ids. Version sent on update/delete/restore/values; 409 → reload + warning.
5. Rights: PERSONAL fields defined only with `people.personal.write`; values read/written per category; list offers only
   readable, non-archived fields; a 403/400 on custom filters/columns says why and offers to drop them. Server is the guard (#575).
6. PERSONAL values loaded only when the tab opens (audited read). D2 help line warns against identity/bank fields.
7. Arabic copy: own words, clear; ar/en `fields.*` keys identical (120/120). Mocks are synthetic.

## Non-blocking (T-0116)
q577-1 … q577-3.
