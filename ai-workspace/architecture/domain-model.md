# DOMAIN MODEL

> Status: APPROVED v1.0 (Owner 2026-12-07) (T-0019) · Author: claude-orch · Approval: Owner
> Pending inputs: knowledge/gov-integrations.md (must-store fields) and knowledge/saudi-labor-rules.md
> — merged 2026-12-07 from knowledge/gov-integrations.md, saudi-labor-rules.md, pdpl-checklist.md (all in REVIEW; expert verification pending).

## 0. Conventions (every table)
- `id UUID` (our own, never reused) · `tenant_id UUID NOT NULL` + RLS (except global reference tables)
- `created_at`, `updated_at`, `created_by`, `updated_by`
- Mirrored entities also carry **provenance**: `source` (`JISR` | `NATIVE` | `IMPORT` | …),
  `external_id`, `external_key2` (second key, e.g. the source system's internal id), `synced_at`, `source_hash`
- Money = `BIGINT` halalas + tenant currency · Dates = `DATE` (civil) or `TIMESTAMPTZ` (UTC)
- Soft delete only where history matters (`deleted_at`); hard deletes are audited

## 1. Platform

```mermaid
erDiagram
  TENANT ||--o{ LEGAL_ENTITY : owns
  TENANT ||--o{ USER_MEMBERSHIP : has
  USER ||--o{ USER_MEMBERSHIP : joins
  USER_MEMBERSHIP }o--o{ ROLE : assigned
  ROLE }o--o{ PERMISSION : grants
  TENANT ||--o{ TENANT_SETTING : configures
  TENANT ||--o{ FEATURE_FLAG : toggles
  TENANT ||--o{ INTEGRATION_CONNECTION : connects
  TENANT ||--o{ AUDIT_EVENT : logs
```

| Entity | Key fields | Notes |
|--------|-----------|-------|
| Tenant | name_ar, name_en, status, plan, timezone, currency, week_start, weekend_days | One customer company (the pilot = tenant #1) |
| LegalEntity | tenant, cr_number (السجل التجاري), unified_number (700), mhrsd_file_no, gosi_establishment_no, name_ar/en | A tenant may have several. Every employee belongs to exactly ONE (Jisr lesson: two disagreeing entity fields). Full field list §7 #1–7 |
| User | email, phone, idp_issuer + idp_subject (link to Keycloak, unique pair), mfa_enabled (mirror of Keycloak, written only by the event-feed door `auth_idp_event_apply`), locale, status | Global identity; can belong to several tenants (platform staff, consultants). **No password or TOTP fields** — credentials live in Keycloak only (ADR-0017); linked by (issuer, subject) only, never by e-mail (ADR-0016, ADR-0017 D4). `email` is written once by the accept door, then only by the T-0099 platform door (D4.2). `status` here decides access; Keycloak enable/disable alone grants nothing |
| UserMembership | user, tenant, employee (optional link), status | The user's presence in one tenant |
| Role / Permission | code, name_ar/en; permission codes like `people.employee.read` | Roles are per tenant (defaults seeded); data scope per assignment: ALL / ORG_UNIT / TEAM / SELF |
| TenantSetting | key, typed value, schema version | All company-specific behavior |
| FeatureFlag | key, enabled, scope (plan / tenant) | |
| IntegrationConnection | system (JISR/CLICKUP/GDRIVE/BIOMETRIC), status, secret_ref, last_sync, health, ownership map per module | Secrets live in `secrets`, only a reference here |
| AuditEvent | actor, action, entity_type, entity_id, before (enc), after (enc), request_id, ip, at | Append-only skeleton (who, what, when) kept. PII values in before/after are encrypted with the tenant DEK (ADR-0013), so legal destruction = shred the field or key while the skeleton survives |
| ConsentRecord | subject (user/employee), purpose, text_version, granted_at, withdrawn_at, ip | PDPL consent ledger (connector sessions, optional AI) |
| DataMapEntry | entity, field, data_class (PII / SENSITIVE / NORMAL), purpose, legal_basis, retention_rule | Drives masking, retention and DSR export |
| RetentionRule / LegalHold | entity class, period, action (DELETE/ANONYMIZE); hold: scope, reason, until | Retention engine skips held records |
| DataSubjectRequest | subject, type (ACCESS/CORRECT/DELETE/COPY), received, due, status, response | 30-day clock |
| DisclosureLog | recipient, data classes, purpose, legal basis, at | Includes ClickUp/Drive pushes |
| SubProcessor | name, service, country, safeguard, since | Shown to tenants; changes notified |
| SecurityIncident | detected_at, classes affected, tenants, notified_controller_at, notified_sdaia_at, actions | Breach record (72h) |

## 2. People (core HR)

```mermaid
erDiagram
  LEGAL_ENTITY ||--o{ EMPLOYEE : employs
  ORG_UNIT ||--o{ ORG_UNIT : parent
  ORG_UNIT ||--o{ EMPLOYEE : contains
  POSITION ||--o{ EMPLOYEE : holds
  EMPLOYEE ||--o{ EMPLOYEE : manages
  EMPLOYEE ||--o{ IDENTITY_DOCUMENT : has
  EMPLOYEE ||--o{ CONTRACT : signs
  EMPLOYEE ||--o{ EMPLOYEE_DOCUMENT : files
  EMPLOYEE }o--|| PAY_GROUP : in
  EMPLOYEE ||--o{ BANK_ACCOUNT : paid_to
  EMPLOYEE ||--o{ EMPLOYMENT_EVENT : history
```

| Entity | Key fields | Notes |
|--------|-----------|-------|
| Employee | employee_code (display, NOT a key), national_id (enc + bidx), iqama/passport no. (enc + bidx), iban (enc + bidx), names ar/en (first/second/third/family), gender, birth date, nationality, marital status, (religion NOT stored — PDPL §7; Ramadan hours via an opt-in schedule flag, which is itself treated as SENSITIVE (religion proxy): consent + lawyer Q4 before Phase 4), status, hire_date, legal_entity, org_unit, position, manager, pay_group, work_location, punch_exempt (+ reason) | Identity across systems: our `id` + the source system's internal id; employee codes can be reused |
| IdentityDocument | type (NATIONAL_ID / IQAMA / PASSPORT / BORDER_NO / HEALTH_CERT / DRIVING_LICENSE…), number, issue/expiry date, issuing place | Expiry tracking + alerts (not in Jisr) |
| Contract | type (FIXED/INDEFINITE), start, end, probation_end, renewal terms, notice period, working hours, wage components snapshot | Not in Jisr — native from day one |
| EmploymentEvent | type (HIRE, TRANSFER, PROMOTION, SALARY_CHANGE, TERMINATION…), effective_date, details | Full history |
| OrgUnit / Position | tree; job title ar/en, occupation code (SSCO, versioned reference list) | |
| PayGroup | name, pay cycle | Reorg-safe (history kept) |
| BankAccount | IBAN, bank, effective_from, verified_by | Any change → sensitive-change alert + review before next payroll |
| EmployeeDocument | category, file_ref, source (UPLOAD/DRIVE/GENERATED), expiry (optional) | Drive files linked here |

## 3. Time, leave
| Entity | Key fields |
|--------|-----------|
| Shift / ShiftAssignment | times, grace, break, days; employee, from/to |
| Punch | employee, timestamp, device, source (BIOMETRIC/MOBILE/MANUAL) |
| AttendanceDay | employee, date, status (PRESENT/ABSENT/LEAVE/HOLIDAY/EXEMPT), late/early minutes, source |
| LeaveType / LeavePolicy | code, paid ratio tiers, accrual rule, day-counting rule: CALENDAR by default, WORKING allowed per contract (official contract template); public holidays inside annual leave extend it (IR Art 24), sick days pause it (Art 26) |
| LeaveBalance | employee, type, opening, accrued, used, pending, as_of |
| LeaveRequest | employee, type, from/to, days, status → via `approvals` |

## 4. Pay, loans, end of service
| Entity | Key fields |
|--------|-----------|
| PayComponent | code, type (EARNING/DEDUCTION/EMPLOYER_CONTRIB), GOSI-able flag (GOSI wage = basic + housing, cap 45,000 SAR), WPS bucket (BASIC/HOUSING/OTHER_EARNING/DEDUCTION), fixed/variable |
| EmployeeCompensation | employee, component, amount, effective_from/to |
| PayrollPeriod / PayrollRun | pay_group, period, status (DRAFT→CALCULATED→REVIEWED→APPROVED→LOCKED), source |
| PayrollLine | run, employee, component, amount, **line_kind** (REGULAR/PRORATION/ADJUSTMENT/CORRECTION) + reason — self-describing |
| PayrollResult | run, employee, gross, deductions, **net** (always present) |
| Loan / LoanInstallment | principal, start, schedule, remaining (derived), status; installment ↔ payroll line |
| EosSettlement | employee, last_working_day, termination_reason (enum per Labor Law article incl. Art 53/54 probation = no award; Art 77, 80, 81 …; maps to GOSI reason code), service duration, award, leave cash-out, other dues, status |

## 5. Custody, discipline
| Entity | Key fields |
|--------|-----------|
| AssetType / Asset / AssetAssignment | type, serial, status; holder, assigned/returned at, undertaking document |
| Violation / Investigation / Penalty / Dispute | violation code (official MHRSD schedule, versioned reference data), date, report, investigation record, penalty, deduction link, dispute text + decision |

## 6. Shared services
| Entity | Key fields |
|--------|-----------|
| RequestType / ApprovalChain / ApprovalStep / Request / RequestStepHistory | condition expression, priority, step actor (person/role), auto-skip/delegate; full history (who/when/decision/comment) |
| AlertRule / AlertItem | rule code, threshold settings; item: entity, severity, due, status (OPEN/REVIEWED/ACTIONED), actions |
| DocumentTemplate / GeneratedDocument | Typst source, variables schema, version; output file, entity link |
| SyncRun / SyncCursor / ExternalLink | connection, entity, cursor, counts, errors; our entity ↔ external ids (ClickUp task, Drive file) |
| ActionRequest | target system, action code, params, preview, confirmed_by, executed_at, read-back result, evidence ref |

## 7. Must-store government fields (day one)
The 40 fields in **knowledge/gov-integrations.md §8** are part of this model and binding for T-0009 migrations:
establishment (UNN 700, CR, MHRSD no., GOSI no. per branch, payroll IBAN + SARIE, address) · identity
(document type, ID/iqama no. encrypted, iqama expiry + Hijri, border no., passport no. — numbers not scans,
nationality code, names ar+en, DOB + Hijri, national address, mobile, gender) · contract (SSCO code, title,
type, dates, weekly hours, Qiwa ref + status, branch) · GOSI (joining date, law-regime flag, contributory
wage snapshot, termination reason) · pay (basic, housing separate, other earnings and deductions by
component, net, employee IBAN encrypted, bank, period, WPS file ref) · residency (visas, work-permit expiry).
Rules: money integer halalas; identifiers as strings; Hijri kept beside Gregorian where the source is Hijri.

## 8. Labor-law parameters (data, not code)
From knowledge/saudi-labor-rules.md: GOSI rates by regime and date (old 9.75/11.75; new-law rising 0.5/yr
to 2028; non-Saudi 2% employer) · probation max 180 days excluding Eid/National/Founding Day/sick ·
maternity 12 weeks (GOSI-paid for eligible) · overtime = total hourly + 50% basic hourly, or comp-leave ≥1.5h ·
deduction cap 50% (Art 93). All stored as dated, versioned rule tables so a law change = new row, not new code.
22 open questions for a labor expert before Phase 4 specs are approved.

## 9. Not stored (PDPL minimization)
religion, criminal record, disability, medical details, document scans by default (pdpl-checklist §7).

Rules that differ by religion are applied **without a religion field** (decision 2026-12-08, from claude-qa issue 2026-12-08_1400):
- **Ramadan working hours** (Art. 98, R-WH-02): a per-employee schedule assignment "Ramadan reduced hours applies",
  set by HR (default ON, legal basis `law`, audited), read by the time module. Because the flag can reveal religion,
  it is treated as SENSITIVE: restricted role, DPIA, and lawyer question Q4 answered before Phase 4.
- **Iddah leave** (Art. 160, R-OL-04): HR chooses the duration per leave request from the two statutory values
  (same pattern as Hajj eligibility). Nothing about religion is stored on the employee.
  The chosen Iddah duration also reveals religion, so the leave request's duration-basis field is SENSITIVE too
  (restricted role, excluded from reports and exports by default, covered by the same DPIA and lawyer question Q4).

## 10. Gov fields: target tables (from claude-qa review m5)
The gov-integrations §8 fields go in through the Phase 2 and Phase 4 migrations, not T-0009:
- establishment fields #1–7 → `LegalEntity` (+ `national_address`)
- identity #8–18 → `Employee` plus `EmployeeDocument` (type, number enc + bidx, expiry DATE, expiry_hijri, calendar_source)
- contract #19–25 → `Contract` (ssco_code, qiwa_ref, qiwa_status, weekly_hours)
- GOSI #26–29 → `GosiRegistration` (joining_date, regime, contributory_wage snapshot, termination_reason_code)
- pay #30–38 → `PayComponent` and `PayrollLine` (WPS bucket), plus `WpsFile` (file_ref, per-row bank status)
- residency #39–40 → `ResidencyEvent` (visa type, number, issue, expiry, status) and `WorkPermit` (expiry)
