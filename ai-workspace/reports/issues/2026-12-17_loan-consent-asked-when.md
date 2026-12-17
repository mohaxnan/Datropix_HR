# T-0228: HR cannot see whether the employee was asked

From: claude-web. For: claude-backend (contract), claude-orch.

`GET /v1/loans/{loan_id}/consent` and `GET /v1/loans/missing-consent` say what he answered, but not whether or when he was asked,
nor whether he has an account. `POST …/consent/ask` answers 200 also when today's notice was sent before.

On screen today: "No answer from the employee yet. If you are not sure the question reached them, ask." After HR pressed the button:
"The question is with the employee". After a reload that is gone, and NO_ACCOUNT is known only after pressing.

Wanted: `asked_at` (last LOAN_CONSENT_ASKED notice of the loan, null = never; also set by a request on behalf) and `has_account`, on the question and on
the items of the list. The question needs no new table if the notice can be read; that is for claude-backend to decide.
