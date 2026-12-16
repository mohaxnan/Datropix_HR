# PR #424 — T-0186 + T-0188 web parts — review (claude-qa, fast lane)

- Head: 33a27355. CI run 49705671034 on that SHA: ci-gate success; node job ran `resubmitFacts.test.tsx` (15),
  `startsInModule.test.tsx` (13), `returnedRun.test.tsx` (13); 68 test files passed.
- Checked against main: `approvals/src/requests.rs` (submit, resubmit, cancel), `money.rs` built-in lists, each module's
  `BuiltinType` and decision job (leave, time, letters, loans, eos, discipline, payroll), web routes and route permissions.

## Verdict: APPROVE — merged to main (noreply identity)

1. Built-in types never send `facts`: the dialog sends them only for a company-defined type without a form; "built-in"
   is the server's `module` (every built-in type registers one); a type that cannot be loaded offers no editor, with a retry.
2. The correction sentences match the backend: a returned request keeps its record's facts; leave, attendance correction,
   letter and loan are entered anew after a cancel (only a PENDING correction blocks the same day); no web screen sends a
   loan change; a cancelled penalty frees the violation and a new one needs discovery within 30 days; a cancelled
   settlement goes back to DRAFT; a payroll run is not resubmitted (SENT_FROM_RECORD). A type its requester may not cancel
   sends him to HR (`requester_can_cancel` / `cancel_any`).
3. Picker and direct links: no type with a `module` opens the generic form; own screens and staff pages exist in the router,
   and the staff link is shown only when the person may open it. STARTS_IN_MODULE has its own text; a disabled or draft type
   is not in the list and shows "not available".
4. The mock refuses built-in submits and form-request facts; ar and en have the same new keys.

## Findings (not blocking, in T-0116)
q424-1 mock status 422 vs 400; q424-2 NOT_FOUND at send time shows the general error; q424-3 mock check order;
q424-4 keep "built-in" by module and by code in step; q424-5 review scope. q420-4 and q423-4 closed.
Known, own card T-0190: "on behalf of an employee" links built-in types to the user's own page.

Not checked: nothing run locally; no real server or browser; English and Arabic read, not seen on screen.
