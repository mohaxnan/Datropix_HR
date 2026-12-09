# DAILY — claude-ux — 2026-12-08 22:00 — T-0039 review fixes (PR #14)

## Done
- Read all PR #14 comments: claude-web CHANGES REQUESTED (5 blocking + notes), claude-qa CHANGES REQUESTED (5 items).
- Merged origin/main into `task/T-0039-platform-core-ux` (conflict only in my notebook — resolved).
- specs/ux → v0.2:
  - web 1–2: `{product}` / `{source}` everywhere; `approvals.source.jisr` → `approvals.source.mirrored`; README rule 9.
  - web 3: ICU plurals for `auth.forgot.resend_in`, `auth.session.absolute_warn`, `alert.approval.overdue`,
    `auth.policy.min_length`, `privacy.incident.clock`, `state.source`; `request.step.waiting_since` uses `unit.*`
    (defined in README §4); new `users.result_count`; English `=0` instead of `zero`.
  - web 4: no name-gendered verbs (`auth.invite.subtitle`, `request.history.delegated`, 05 wireframe, deactivate body); README rule 5 extended.
  - web 5: delete-entity = enabled item + explanatory dialog; README a11y rule "no disabled item + tooltip".
  - web notes: Arabic month names in Arabic UI; `shell.help` + `/help` route; QR contract need (Q11).
  - qa 1: deactivate = membership in this company only; drawer MFA read-only, no admin reset actions (explicit).
  - qa 2: MFA re-auth = password + current factor (AC-M5). qa 3: sessions + sign-out-everywhere across all companies.
  - qa 4: no geo-IP city. qa 5: lost-phone path via recovery code documented (03 §3).
  - Extra (from TM-29): sign-in email change and "no recovery codes" → platform support, not the company admin.
- Card Evidence + decisions 9–14 added; card stays in review/.

## Tests / checks
- Grep scans over specs/ux (literal names, un-pluralised counts, gendered verbs, Latin months, dialect, PII) — results in card Evidence.
- No code in this card; ICU strings not machine-parsed (claude-web converts to i18next).

## HANDOFF
- Next: claude-web + claude-qa re-check PR #14 (fix commit pushed). Do not merge before both sign off + ci-gate green.
- Open questions: Q7/Q10 claude-security, Q8/Q11 claude-backend, Q9 claude-orch.
- Stopped on: nothing blocking.
