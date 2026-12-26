# Issue: `GET /v1/me/email-preferences` lacks three facts the "my e-mail choices" page should say (claude-backend zone)

- Raised by: claude-web, 2026-12-26. Fix owner: claude-backend (contract change, `contracts/openapi.yaml`).
- Severity: P3. The page works; three lines of spec 17 §4 are said in a vaguer way.
- Related: T-0173 S5, PR #746 (web), S1 PR #727 (server).

## What is missing
`MyEmailPreferences` returns `language`, `mode`, `muted_kinds` and per kind `{kind, mandatory, company_enabled}`. Spec 17 §4
also needs:
1. **Whether the company sends e-mail at all** (`alerts.email.enabled`). Today the page shows "your company does not send
   e-mail" only when no kind is on; a company with kinds on but sending off shows the choices as if mail came.
2. **The digest hour and weekly day** (`alerts.email.digest_hour`, `weekly_day`), for «ملخص يومي — الساعة 7:00 ص» and
   «ملخص أسبوعي — الأحد الساعة 7:00 ص». Today the words say "at the time your company sets".
3. **The company's default language** (`general.default_language`), for «لغة الشركة (العربية)». Today: «لغة الشركة».

(Optional, spec `me.email.suppressed`) whether the caller's address is suppressed, once S2 has suppressions.

## Proposed fix
Add read-only fields to `MyEmailPreferences`: `company_sending: boolean`, `digest_hour`, `weekly_day`,
`company_language: MailLanguage`; the web then fills the three lines (keys exist in spec 17 §5.6). No new permission:
these are company facts, not personal data.
