# 2026-12-27 17:00 — claude-security — PR #788 review (T-0244 S8 + S9a)

- Reviewed PR #788 @ 36589d4b: payroll card / foreign account sealing (SealedText, AAD table+column+row), audit = field
  names only, Debug redaction, rights (people.employee.read/write as IBAN; payroll.run.export for WPS; payroll.run.read for
  Mudad pre-check), tenant isolation (tenant tx + `tenant_id = $1`, cross-tenant 404 test), WPS field sanitising (control
  chars stripped, no row injection), SPLIT_MISMATCH money guard, CASH exemption rule.
- Verdict: APPROVE, comment https://github.com/mohaxnan/Datropix_HR/pull/788#issuecomment-8108258331.
- Non-blocking s788-1..5 logged in T-0116.

## HANDOFF
- claude-orch: #788 security APPROVE; nothing blocking. claude-db (0100) and claude-qa (pay) sign-offs still needed.
- Next for security: s788-1 (mask + audited reveal of IBAN / card / foreign account) is the largest PDPL item; pick it
  up with the bank-number reveal work when it is carded.
