//! Shared fixtures for the db integration tests. Synthetic data only (no real names or e-mails).
//! Fixtures are written as `app_migrator` (the owner); FORCE RLS applies to it as well, so tenant
//! rows are written inside a transaction that sets `app.tenant_id` first.

#![allow(dead_code)] // Each test file uses a different subset.
#![allow(clippy::expect_used)]

use db::testing::TestDb;
use kernel::{TenantContext, TenantId};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

/// A tenant-owned table and the fixture the isolation tests use to attack it.
#[derive(Debug, Clone, Copy)]
pub struct TenantTable {
    pub name: &'static str,
    /// One valid INSERT of a new row, as a runtime role writes it: WITHOUT `id` (the database
    /// generates ids, security S3). Binds: `$1` tenant id, `$2` a user id, `$3` a membership id of
    /// that tenant. tests/isolation.rs runs it with tenant B's ids from inside tenant A (must fail),
    /// with A's tenant + membership and a user not yet in A (must succeed: the positive control),
    /// and runs cross-tenant UPDATE/DELETE/move on every table.
    pub insert: &'static str,
}

/// T-0149: `WITH s` = a new open attendance sheet of tenant `$1` (its first legal entity; the month derives from
/// the user id, so the fixture can run once per runtime role in the same tenant).
macro_rules! sheet_cte {
    () => {
        "WITH s AS (INSERT INTO time_sheets (tenant_id, legal_entity_id, month) \
         SELECT $1, id, (DATE '2030-01-01' + make_interval(months => \
         ('x' || left(md5($2::text), 6))::bit(24)::int % 1200))::date \
         FROM legal_entities LIMIT 1 RETURNING tenant_id, id, month)"
    };
}

/// T-0149: [`sheet_cte`] plus `v` = its first version, not confirmed yet.
macro_rules! sheet_version_cte {
    () => {
        concat!(
            sheet_cte!(),
            ", v AS (INSERT INTO time_sheet_versions (tenant_id, sheet_id, version_no, closed_through, policy, \
             confirmed_by_membership_id) SELECT tenant_id, id, 1, month + 27, '{}', $3 FROM s \
             RETURNING tenant_id, id, closed_through)"
        )
    };
}

/// Every tenant-owned table. The catalog test fails when the set of tables with a `tenant_id`
/// column (outside the global allow-list) differs from this list, so a new tenant table cannot go
/// green without its read AND write isolation tests (CONSTRAINTS rule 7): adding it here with its
/// insert fixture is all it takes for tests/isolation.rs to cover it.
///
/// A slice on purpose: its length is never written by hand, so two branches that each add a table
/// merge to a list that still compiles (a counted array merged to a wrong number three times).
pub const TENANT_TABLES: &[TenantTable] = &[
    // T-0113 approvals: parents (type, request) are created in the same statement; codes derive
    // from the user id so the fixture can run once per runtime role in the same tenant.
    TenantTable {
        name: "approval_chains",
        insert: "WITH t AS (INSERT INTO approval_request_types (tenant_id, code, name_ar, name_en) \
                 VALUES ($1, 'fixture_chain_' || replace($2::text, '-', '_'), 'نوع', 'type') RETURNING tenant_id, id) \
                 INSERT INTO approval_chains (tenant_id, request_type_id, name, priority, steps) \
                 SELECT tenant_id, id, 'chain', 0, '[{\"actor\": \"ROLE\"}]' FROM t",
    },
    TenantTable {
        name: "approval_delegations",
        insert: "INSERT INTO approval_delegations (tenant_id, from_membership_id, to_membership_id, starts_on, ends_on, \
                 created_by_membership_id) VALUES ($1, $3, $3, '2026-12-01', '2026-12-31', $3)",
    },
    // T-0147: a form version of a type created in the same statement.
    TenantTable {
        name: "approval_form_versions",
        insert: "WITH t AS (INSERT INTO approval_request_types (tenant_id, code, name_ar, name_en) \
                 VALUES ($1, 'fixture_form_' || replace($2::text, '-', '_'), 'نوع', 'type') RETURNING tenant_id, id) \
                 INSERT INTO approval_form_versions (tenant_id, request_type_id, version, created_by_membership_id) \
                 SELECT tenant_id, id, 1, $3 FROM t",
    },
    TenantTable {
        name: "approval_history",
        insert: "WITH t AS (INSERT INTO approval_request_types (tenant_id, code, name_ar, name_en) \
                 VALUES ($1, 'fixture_hist_' || replace($2::text, '-', '_'), 'نوع', 'type') RETURNING tenant_id, id), \
                 r AS (INSERT INTO approval_requests (tenant_id, request_type_id, requester_membership_id, subject_ref, \
                 chain_id, chain_version, steps, current_step, assignee_role_code) \
                 SELECT tenant_id, id, $3, $3, gen_random_uuid(), 1, '[]', 1, 'owner' FROM t RETURNING tenant_id, id) \
                 INSERT INTO approval_history (tenant_id, request_id, round, event, actor_membership_id) \
                 SELECT tenant_id, id, 1, 'SUBMIT', $3 FROM r",
    },
    TenantTable {
        name: "approval_request_types",
        insert: "INSERT INTO approval_request_types (tenant_id, code, name_ar, name_en) \
                 VALUES ($1, 'fixture_' || replace($2::text, '-', '_'), 'نوع', 'type')",
    },
    TenantTable {
        name: "approval_requests",
        insert: "WITH t AS (INSERT INTO approval_request_types (tenant_id, code, name_ar, name_en) \
                 VALUES ($1, 'fixture_req_' || replace($2::text, '-', '_'), 'نوع', 'type') RETURNING tenant_id, id) \
                 INSERT INTO approval_requests (tenant_id, request_type_id, requester_membership_id, subject_ref, \
                 chain_id, chain_version, steps, current_step, assignee_role_code) \
                 SELECT tenant_id, id, $3, $3, gen_random_uuid(), 1, '[]', 1, 'owner' FROM t",
    },
    // T-0249 S2: the company's own areas (no code: nothing unique to collide).
    TenantTable {
        name: "areas",
        insert: "INSERT INTO areas (tenant_id, name_ar, name_en, country) VALUES ($1, 'منطقة', 'fixture', 'SAU')",
    },
    // T-0244 S4: a queued operation with its job, created in the same statement; the key is new per run.
    TenantTable {
        name: "async_operations",
        insert: "WITH j AS (INSERT INTO jobs (tenant_id, kind) VALUES ($1, 'fixture.operation') RETURNING tenant_id, id) \
                 INSERT INTO async_operations (tenant_id, kind, idempotency_key, subject_id, requested_by_membership_id, job_id) \
                 SELECT tenant_id, 'fixture.operation', gen_random_uuid(), gen_random_uuid(), $3, id FROM j",
    },
    TenantTable {
        name: "audit_events",
        insert: "INSERT INTO audit_events (tenant_id, actor_kind, actor_user_id, actor_membership_id, action, entity_type) \
                 VALUES ($1, 'USER', $2, $3, 'platform.fixture.create', 'fixture')",
    },
    // T-0249 S1: the company's own business units and grades (no code: nothing unique to collide).
    TenantTable {
        name: "business_units",
        insert: "INSERT INTO business_units (tenant_id, name_ar, name_en) VALUES ($1, 'وحدة عمل', 'fixture')",
    },
    // T-0117 people tables: the parent row is the attacker's own seeded one (no tenant filter), so
    // with B's tenant id the row is (B, A's parent) and WITH CHECK refuses it.
    TenantTable {
        name: "contracts",
        insert: "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, weekly_hours, basic_salary) \
                 SELECT $1, id, 'INDEFINITE', DATE '2026-01-01', 48, 100000 FROM employees LIMIT 1",
    },
    // T-0211 S1: a probation end of a new contract of the attacker's seeded employee, with an opinion.
    TenantTable {
        name: "contract_reviews",
        insert: "WITH c AS (INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, probation_end_date, \
                 weekly_hours, basic_salary) \
                 SELECT $1, id, 'INDEFINITE', DATE '2026-01-01', DATE '2026-03-31', 48, 100000 FROM employees LIMIT 1 \
                 RETURNING tenant_id, employee_id, id) \
                 INSERT INTO contract_reviews (tenant_id, employee_id, contract_id, subject, stage, due_date, opinion, \
                 opinion_at, opinion_by_membership_id) \
                 SELECT tenant_id, employee_id, id, 'PROBATION_END', 0, DATE '2026-03-31', 'CONFIRM', now(), $3 FROM c",
    },
    // T-0278 S0: a salary change of its own contract, with its history line.
    TenantTable {
        name: "contract_pay_changes",
        insert: "WITH c AS (INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, weekly_hours, \
                 basic_salary) SELECT $1, id, 'INDEFINITE', DATE '2026-01-01', 48, 100000 FROM employees LIMIT 1 \
                 RETURNING tenant_id, employee_id, id), \
                 h AS (INSERT INTO employment_events (tenant_id, employee_id, event_type, effective_date) \
                 SELECT tenant_id, employee_id, 'SALARY_CHANGE', DATE '2026-02-01' FROM c RETURNING id) \
                 INSERT INTO contract_pay_changes (tenant_id, contract_id, change_no, effective_from, basic_salary, \
                 housing_allowance, other_allowances, reason, history_event_id, created_by_membership_id) \
                 SELECT c.tenant_id, c.id, 1, DATE '2026-02-01', 110000, 0, 0, 'Synthetic', h.id, $3 FROM c, h",
    },
    TenantTable {
        name: "demo_notes",
        insert: "INSERT INTO demo_notes (tenant_id, author_membership_id, body) VALUES ($1, $3, 'x')",
    },
    // T-0200 employee file.
    TenantTable {
        name: "employee_dependants",
        insert: "INSERT INTO employee_dependants (tenant_id, employee_id, relationship, purposes) \
                 SELECT $1, id, 'SON', '{MEDICAL_INSURANCE}' FROM employees LIMIT 1",
    },
    // T-0210: a half-entered person.
    TenantTable {
        name: "employee_drafts",
        insert: "INSERT INTO employee_drafts (tenant_id, created_by_membership_id) VALUES ($1, $3)",
    },
    // T-0264 S1: the company's new-hire form (the code derives from the user id: once per runtime role), its
    // papers, a pre-hire space without a draft, and a paper of a space made in the same statement.
    TenantTable {
        name: "prehire_form_fields",
        insert: "INSERT INTO prehire_form_fields (tenant_id, code, required) VALUES ($1, 'f_' || left(md5($2::text), 12), true)",
    },
    TenantTable {
        name: "prehire_paper_types",
        insert: "INSERT INTO prehire_paper_types (tenant_id, name_ar, name_en, required, sort_order) \
                 VALUES ($1, 'ورقة', 'fixture', true, 1)",
    },
    TenantTable {
        name: "prehire_spaces",
        insert: "INSERT INTO prehire_spaces (tenant_id, sections, created_by_membership_id) VALUES ($1, '{PERSONAL}', $3)",
    },
    TenantTable {
        name: "prehire_space_papers",
        insert: "WITH s AS (INSERT INTO prehire_spaces (tenant_id, sections, created_by_membership_id) \
                 VALUES ($1, '{PAPERS}', $3) RETURNING tenant_id, id) \
                 INSERT INTO prehire_space_papers (tenant_id, space_id, name_ar, name_en, required, sort_order) \
                 SELECT tenant_id, id, 'ورقة', 'fixture', true, 1 FROM s",
    },
    TenantTable {
        name: "employee_emergency_contacts",
        insert: "INSERT INTO employee_emergency_contacts (tenant_id, employee_id, call_order, relationship) \
                 SELECT $1, id, 1, 'SIBLING' FROM employees LIMIT 1",
    },
    // T-0238: a company's own employee field, and a value of one (the field in the same statement). The labels
    // derive from the user id, so the fixture can run once per runtime role.
    TenantTable {
        name: "employee_field_definitions",
        insert: "INSERT INTO employee_field_definitions (tenant_id, field_type, category, label_ar, label_en, position) \
                 VALUES ($1, 'TEXT', 'JOB', 'حقل ' || left(md5($2::text), 12), 'Field ' || left(md5($2::text), 12), 1)",
    },
    TenantTable {
        name: "employee_field_values",
        insert: "WITH d AS (INSERT INTO employee_field_definitions (tenant_id, field_type, category, label_ar, label_en, \
                 position) VALUES ($1, 'YES_NO', 'PERSONAL', 'قيمة ' || left(md5($2::text), 12), \
                 'Value ' || left(md5($2::text), 12), 1) RETURNING tenant_id, id) \
                 INSERT INTO employee_field_values (tenant_id, employee_id, field_id, value) \
                 SELECT d.tenant_id, e.id, d.id, 'true'::jsonb FROM d, employees e LIMIT 1",
    },
    // T-0239: a saved view of the employee list (name random: the fixture runs once per runtime role).
    TenantTable {
        name: "employee_list_views",
        insert: "INSERT INTO employee_list_views (tenant_id, owner_membership_id, name, columns, filters) \
                 VALUES ($1, $3, 'View ' || left(md5(random()::text), 12), '{NAME_AR}', '{}'::jsonb)",
    },
    // One row per employee: a new employee of the same tenant comes with it.
    TenantTable {
        name: "employee_private_details",
        insert: "WITH e AS (INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
                 family_name_en, nationality, gender, hire_date, legal_entity_id) \
                 SELECT $1, 'FP' || left(md5(random()::text), 20), 'أ', 'ب', 'A', 'B', 'SAU', 'MALE', DATE '2026-01-01', id \
                 FROM legal_entities LIMIT 1 RETURNING tenant_id, id) \
                 INSERT INTO employee_private_details (tenant_id, employee_id) SELECT tenant_id, id FROM e",
    },
    TenantTable {
        name: "employee_qualifications",
        insert: "INSERT INTO employee_qualifications (tenant_id, employee_id, level, subject) \
                 SELECT $1, id, 'BACHELOR', 'fixture' FROM employees LIMIT 1",
    },
    TenantTable {
        name: "employees",
        insert: "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
                 family_name_en, nationality, gender, hire_date, legal_entity_id) \
                 SELECT $1, 'FX' || left(md5(random()::text), 20), 'أ', 'ب', 'A', 'B', 'SAU', 'MALE', DATE '2026-01-01', id \
                 FROM legal_entities LIMIT 1",
    },
    TenantTable {
        name: "employment_changes",
        insert: "INSERT INTO employment_changes (tenant_id, employee_id, effective_date, reason, fields, \
                 requested_by_membership_id) \
                 SELECT $1, id, DATE '2027-01-01', 'fixture', '{MANAGER}', $3 FROM employees LIMIT 1",
    },
    TenantTable {
        name: "employment_events",
        insert: "INSERT INTO employment_events (tenant_id, employee_id, event_type, effective_date) \
                 SELECT $1, id, 'HIRE', DATE '2026-01-01' FROM employees LIMIT 1",
    },
    // T-0173 S2 e-mail outbox: a mail, a mail with its notice (both made in the statement, one item per
    // notice), and a refusal of an address hashed from the user id (one open row per address).
    TenantTable {
        name: "email_outbox",
        insert: "INSERT INTO email_outbox (tenant_id, membership_id, purpose) VALUES ($1, $3, 'TEST')",
    },
    TenantTable {
        name: "email_outbox_items",
        insert: "WITH o AS (INSERT INTO email_outbox (tenant_id, membership_id, purpose) VALUES ($1, $3, 'NOTICE') \
                          RETURNING tenant_id, id), \
                      n AS (INSERT INTO notifications (tenant_id, recipient_membership_id, kind, entity_type, entity_id, \
                              dedupe_key) VALUES ($1, $3, 'LETTER_READY', 'HR_LETTER', gen_random_uuid(), \
                              'fixture:' || $2::text) RETURNING id) \
                 INSERT INTO email_outbox_items (tenant_id, outbox_id, notification_id) SELECT o.tenant_id, o.id, n.id FROM o, n",
    },
    TenantTable {
        name: "email_suppressions",
        insert: "INSERT INTO email_suppressions (tenant_id, membership_id, reason, address_sha256) \
                 VALUES ($1, $3, 'PERMANENT_REFUSAL', sha256(convert_to($2::text, 'UTF8')))",
    },
    // T-0173 e-mail: one preference row per member and one sending server per company, so the
    // fixtures upsert (the seeded row exists and the fixture runs once per runtime role). With B's
    // tenant id WITH CHECK refuses the insert before the conflict is looked at.
    TenantTable {
        name: "email_preferences",
        insert: "INSERT INTO email_preferences (tenant_id, membership_id, language, mode) VALUES ($1, $3, 'EN', 'DAILY') \
                 ON CONFLICT (tenant_id, membership_id) DO UPDATE SET mode = EXCLUDED.mode",
    },
    TenantTable {
        name: "email_transports",
        insert: "INSERT INTO email_transports (tenant_id, host, port, security, username, from_address) \
                 VALUES ($1, 'smtp.example.test', 587, 'STARTTLS', 'fixture', 'fixture@example.test') \
                 ON CONFLICT (tenant_id) DO UPDATE SET host = EXCLUDED.host",
    },
    TenantTable {
        name: "feature_flags",
        insert: "INSERT INTO feature_flags (tenant_id, key, enabled) VALUES ($1, 'fixture.flag', true)",
    },
    TenantTable {
        name: "grades",
        insert: "INSERT INTO grades (tenant_id, name_ar, name_en, sort_order) VALUES ($1, 'درجة', 'fixture', 1)",
    },
    // The ledger row needs a run-once job of the same tenant: created in the same statement (T-0110).
    TenantTable {
        name: "identity_documents",
        insert: "INSERT INTO identity_documents (tenant_id, employee_id, document_type, expiry_date) \
                 SELECT $1, id, 'PASSPORT', DATE '2027-01-01' FROM employees LIMIT 1",
    },
    TenantTable {
        name: "job_external_actions",
        insert: "WITH j AS (INSERT INTO jobs (tenant_id, kind) VALUES ($1, 'fixture.external.push') RETURNING tenant_id, id) \
                 INSERT INTO job_external_actions (tenant_id, action_request_id, attempt, job_id) \
                 SELECT tenant_id, gen_random_uuid(), 1, id FROM j",
    },
    // One schedule per (tenant, name): the name derives from the user id so the fixture can run
    // once per runtime role in the same tenant.
    TenantTable {
        name: "job_schedules",
        insert: "INSERT INTO job_schedules (tenant_id, name, kind, cron) \
                 VALUES ($1, 'fixture_' || replace($2::text, '-', '_'), 'demo.echo', '0 2 * * *')",
    },
    TenantTable {
        name: "jobs",
        insert: "INSERT INTO jobs (tenant_id, kind) VALUES ($1, 'demo.echo')",
    },
    // T-0118 leave tables: parents come from the attacker's own seeded rows (no tenant filter), and
    // codes / dates derive from the user id so the fixture can run once per runtime role.
    TenantTable {
        name: "leave_balances",
        insert: "INSERT INTO leave_balances (tenant_id, employee_id, leave_type_code, adjustment_x100) \
                 SELECT $1, id, 'fx_' || left(md5($2::text), 12), 100 FROM employees LIMIT 1",
    },
    // T-0252 S3: an employee's own leave year (a fresh employee: one row per employee).
    TenantTable {
        name: "leave_employee_balance_years",
        insert: "WITH e AS (INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
                 family_name_en, nationality, gender, hire_date, legal_entity_id) \
                 SELECT $1, 'FY' || left(md5(random()::text), 20), 'أ', 'ب', 'A', 'B', 'SAU', 'MALE', DATE '2026-01-01', id \
                 FROM legal_entities LIMIT 1 RETURNING tenant_id, id) \
                 INSERT INTO leave_employee_balance_years (tenant_id, employee_id, balance_year, start_month, start_day) \
                 SELECT tenant_id, id, 'CUSTOM', 4, 1 FROM e",
    },
    // T-0252 S1: an employee's dated entitlement (the entitlement in the same statement; the date from the user id).
    TenantTable {
        name: "leave_employee_entitlements",
        insert: "WITH x AS (INSERT INTO leave_entitlements (tenant_id, name_ar, name_en, days_per_year) \
                 VALUES ($1, 'استحقاق', 'Fixture ' || left(md5($2::text), 12), 21) RETURNING tenant_id, id) \
                 INSERT INTO leave_employee_entitlements (tenant_id, employee_id, entitlement_id, effective_from, \
                 days_per_year, source) \
                 SELECT x.tenant_id, e.id, x.id, DATE '2030-01-01' + (('x' || left(md5($2::text), 6))::bit(24)::int % 3000), \
                 21, 'ASSIGNED' FROM x, employees e LIMIT 1",
    },
    TenantTable {
        name: "leave_entitlements",
        insert: "INSERT INTO leave_entitlements (tenant_id, name_ar, name_en, days_per_year) \
                 VALUES ($1, 'استحقاق', 'Fixture ' || left(md5($2::text), 12), 21)",
    },
    TenantTable {
        name: "leave_holidays",
        insert: "INSERT INTO leave_holidays (tenant_id, holiday_date, code, name_ar, name_en) \
                 VALUES ($1, DATE '2030-01-01' + (('x' || left(md5($2::text), 6))::bit(24)::int % 3000), \
                 'FIXTURE', 'عطلة', 'Fixture holiday')",
    },
    // T-0153: a change of a new leave of the attacker's own employee, with its approval request.
    TenantTable {
        name: "leave_changes",
        insert: "WITH t AS (INSERT INTO approval_request_types (tenant_id, code, name_ar, name_en) \
                 VALUES ($1, 'fixture_lc_' || replace($2::text, '-', '_'), 'نوع', 'type') RETURNING tenant_id, id), \
                 a AS (INSERT INTO approval_requests (tenant_id, request_type_id, requester_membership_id, subject_ref, \
                 chain_id, chain_version, steps, current_step, assignee_role_code) \
                 SELECT tenant_id, id, $3, $3, gen_random_uuid(), 1, '[]', 1, 'owner' FROM t RETURNING tenant_id, id), \
                 r AS (INSERT INTO leave_requests (tenant_id, employee_id, leave_type_id, leave_type_code, start_date, \
                 end_date, days, pay_breakdown, status, decided_at) \
                 SELECT $1, e.id, t.id, t.code, DATE '2026-02-01', DATE '2026-02-02', 2, '[]', 'APPROVED', now() \
                 FROM employees e, leave_types t LIMIT 1 RETURNING tenant_id, id, employee_id) \
                 INSERT INTO leave_changes (tenant_id, leave_request_id, employee_id, kind, end_date_before, \
                 end_date_after, days_change_x100, approval_request_id, requested_by_membership_id) \
                 SELECT r.tenant_id, r.id, r.employee_id, 'EXTEND', DATE '2026-02-02', DATE '2026-02-03', 100, a.id, $3 \
                 FROM r, a",
    },
    TenantTable {
        name: "leave_requests",
        insert: "INSERT INTO leave_requests (tenant_id, employee_id, leave_type_id, leave_type_code, start_date, \
                 end_date, days, pay_breakdown) \
                 SELECT $1, e.id, t.id, t.code, DATE '2026-02-01', DATE '2026-02-01', 1, '[]' \
                 FROM employees e, leave_types t LIMIT 1",
    },
    TenantTable {
        name: "leave_types",
        insert: "INSERT INTO leave_types (tenant_id, code, effective_from, name_ar, name_en, balance_rule, day_count) \
                 VALUES ($1, 'fx_' || left(md5($2::text), 12), DATE '2026-01-01', 'نوع', 'Fixture type', 'NONE', 'CALENDAR')",
    },
    // T-0116 d669-1: one correction of a year end (a fresh employee and his line, 0085 d681-1; any membership of the
    // tenant).
    TenantTable {
        name: "leave_year_end_corrections",
        insert: "WITH e AS (INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
                 family_name_en, nationality, gender, hire_date, legal_entity_id) \
                 SELECT $1, 'FC' || left(md5(random()::text), 20), 'أ', 'ب', 'A', 'B', 'SAU', 'MALE', DATE '2026-01-01', id \
                 FROM legal_entities LIMIT 1 RETURNING tenant_id, id), \
                 l AS (INSERT INTO leave_year_end_lines (tenant_id, employee_id, leave_type_code, year_end, held_x100, \
                 kept_x100, lapsed_x100, rule) SELECT tenant_id, id, 'annual', DATE '2027-01-01', 0, 0, 0, 'RESET' FROM e \
                 RETURNING tenant_id, employee_id) \
                 INSERT INTO leave_year_end_corrections (tenant_id, employee_id, leave_type_code, year_end, lapsed_x100, \
                 reason, corrected_by_membership_id) \
                 SELECT l.tenant_id, l.employee_id, 'annual', DATE '2027-01-01', 0, 'Fixture correction', m.id \
                 FROM l, user_memberships m WHERE m.tenant_id = $1 LIMIT 1",
    },
    // T-0252 S3: one year-end line (a fresh employee, so the key never repeats).
    TenantTable {
        name: "leave_year_end_lines",
        insert: "WITH e AS (INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
                 family_name_en, nationality, gender, hire_date, legal_entity_id) \
                 SELECT $1, 'FL' || left(md5(random()::text), 20), 'أ', 'ب', 'A', 'B', 'SAU', 'MALE', DATE '2026-01-01', id \
                 FROM legal_entities LIMIT 1 RETURNING tenant_id, id) \
                 INSERT INTO leave_year_end_lines (tenant_id, employee_id, leave_type_code, year_end, held_x100, kept_x100, \
                 lapsed_x100, rule, cap_days) \
                 SELECT tenant_id, id, 'annual', DATE '2027-01-01', 4000, 3000, 1000, 'CARRY_UP_TO', 30 FROM e",
    },
    TenantTable {
        name: "legal_entities",
        insert: "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'كيان', 'Fixture entity')",
    },
    // role_code must name a role of the same tenant (composite FK), and the seeded membership already
    // holds the tenant's only role, so the fixture creates its own role in the same statement. With
    // B's tenant id the role insert is refused by WITH CHECK first.
    TenantTable {
        name: "membership_roles",
        insert: "WITH r AS (INSERT INTO roles (tenant_id, code, name_ar, name_en) \
                 VALUES ($1, 'fixture_assignee', 'دور', 'Fixture assignee') RETURNING tenant_id, code) \
                 INSERT INTO membership_roles (tenant_id, membership_id, role_code) SELECT tenant_id, $3, code FROM r",
    },
    // The role comes from the attacker's own tenant (RLS hides every other): with B's tenant id the
    // row is (B, A's role) and WITH CHECK refuses it before the composite FK would.
    // T-0130: the dedupe key derives from the user id (the fixture runs once per runtime role).
    TenantTable {
        name: "notifications",
        insert: "INSERT INTO notifications (tenant_id, recipient_membership_id, kind, entity_type, entity_id, \
                 dedupe_key) VALUES ($1, $3, 'LETTER_READY', 'HR_LETTER', $2, 'fixture:' || $2::text)",
    },
    TenantTable {
        name: "org_units",
        insert: "INSERT INTO org_units (tenant_id, name_ar, name_en) VALUES ($1, 'وحدة', 'Fixture unit')",
    },
    TenantTable {
        name: "outbox_events",
        insert: "INSERT INTO outbox_events (tenant_id, event_type) VALUES ($1, 'fixture.thing.created')",
    },
    TenantTable {
        name: "positions",
        insert: "INSERT INTO positions (tenant_id, title_ar, title_en) VALUES ($1, 'وظيفة', 'Fixture position')",
    },
    TenantTable {
        name: "role_permissions",
        insert: "INSERT INTO role_permissions (tenant_id, role_id, permission_code) \
                 SELECT $1, id, 'platform.fixture.write' FROM roles WHERE code = 'owner'",
    },
    TenantTable {
        name: "roles",
        insert: "INSERT INTO roles (tenant_id, code, name_ar, name_en) VALUES ($1, 'fixture_role', 'دور', 'Fixture role')",
    },
    // T-0109: one active key per (tenant, purpose) → the fixture first demotes the active one (a
    // rotation), then inserts the next version (reading `d` forces the UPDATE to run first). With B's
    // tenant id the UPDATE sees nothing (RLS) and
    // WITH CHECK refuses the INSERT.
    TenantTable {
        name: "tenant_data_keys",
        insert: "WITH d AS (UPDATE tenant_data_keys SET status = 'decrypt_only' \
                 WHERE tenant_id = $1 AND purpose = 'field_enc' AND status = 'active' RETURNING version) \
                 INSERT INTO tenant_data_keys (tenant_id, purpose, version, status, kek_id, wrapped_key) \
                 SELECT $1, 'field_enc', 1 + coalesce((SELECT max(version) FROM tenant_data_keys WHERE tenant_id = $1), 0), \
                        'active', coalesce((SELECT kek_ref FROM tenant_keks WHERE tenant_id = $1), 'fixture-kek'), \
                        sha512(convert_to($1::text, 'UTF8')) \
                 WHERE (SELECT count(*) FROM d) >= 0",
    },
    // T-0109: written only through the secrets_* doors, so the runtime roles have no INSERT at all
    // (the own-tenant control expects 42501, like user_memberships). One row per tenant.
    TenantTable {
        name: "tenant_keks",
        insert: "INSERT INTO tenant_keks (tenant_id, kek_ref) VALUES ($1, 'fixture-kek/' || $2::text)",
    },
    // T-0109: one active version per (tenant, name) → revoke the active one first, then insert the
    // next version (reading `d` forces the UPDATE to run first).
    TenantTable {
        name: "tenant_secrets",
        insert: "WITH d AS (UPDATE tenant_secrets SET status = 'revoked', ciphertext = NULL, revoked_at = clock_timestamp() \
                 WHERE tenant_id = $1 AND name = 'fixture.secret' AND status = 'active' RETURNING version) \
                 INSERT INTO tenant_secrets (tenant_id, name, version, status, ciphertext) \
                 SELECT $1, 'fixture.secret', 1 + coalesce((SELECT max(version) FROM tenant_secrets \
                        WHERE tenant_id = $1 AND name = 'fixture.secret'), 0), \
                        'active', sha512(convert_to($1::text, 'UTF8')) \
                 WHERE (SELECT count(*) FROM d) >= 0",
    },
    TenantTable {
        name: "tenant_settings",
        insert: "INSERT INTO tenant_settings (tenant_id, key, value_type, value) VALUES ($1, 'fixture.enabled', 'boolean', 'true')",
    },
    // T-0120 attendance tables: parents come from the attacker's own seeded rows (no tenant filter)
    // or are created in the same statement; codes / instants / dates derive from the user id so the
    // fixture can run once per runtime role.
    TenantTable {
        name: "time_corrections",
        insert: "INSERT INTO time_corrections (tenant_id, employee_id, work_date, check_in_at, reason) \
                 SELECT $1, id, DATE '2030-01-01' + (('x' || left(md5($2::text), 6))::bit(24)::int % 3000), now(), \
                 'Fixture' FROM employees LIMIT 1",
    },
    // T-0207: hours away inside a work day.
    TenantTable {
        name: "time_short_absences",
        insert: "INSERT INTO time_short_absences (tenant_id, employee_id, work_date, starts_at, ends_at, minutes, \
                 month_minutes, reason) \
                 SELECT $1, id, DATE '2030-01-01' + (('x' || left(md5($2::text), 6))::bit(24)::int % 3000), now(), \
                 now() + interval '1 hour', 60, 60, 'Fixture' FROM employees LIMIT 1",
    },
    // T-0207 slice 2: overtime asked for on one day.
    TenantTable {
        name: "time_overtime_requests",
        insert: "INSERT INTO time_overtime_requests (tenant_id, employee_id, work_date, minutes, reason) \
                 SELECT $1, id, DATE '2030-01-01' + (('x' || left(md5($2::text), 6))::bit(24)::int % 3000), 60, \
                 'Fixture' FROM employees LIMIT 1",
    },
    // T-0237: an attendance policy, and whom one covers (the policy in the same statement). The position
    // derives from the user id, so the fixture can run once per runtime role.
    TenantTable {
        name: "time_policies",
        insert: "INSERT INTO time_policies (tenant_id, kind, name, position, applies_to_all, rules) \
                 VALUES ($1, 'EXCUSE', 'Fixture ' || left(md5($2::text), 12), \
                 1 + (('x' || left(md5($2::text), 6))::bit(24)::int % 999), true, '{}'::jsonb)",
    },
    TenantTable {
        name: "time_policy_targets",
        insert: "WITH pol AS (INSERT INTO time_policies (tenant_id, kind, name, position, applies_to_all, rules) \
                 VALUES ($1, 'PUNCH_CORRECTION', 'Fixture ' || left(md5($2::text), 12), \
                 1 + (('x' || left(md5($2::text), 6))::bit(24)::int % 999), false, '{}'::jsonb) \
                 RETURNING tenant_id, id) \
                 INSERT INTO time_policy_targets (tenant_id, policy_id, employee_id) \
                 SELECT pol.tenant_id, pol.id, e.id FROM pol, employees e LIMIT 1",
    },
    // T-0242: the kept position of a self-punch (the punch in the same statement, its instant from the user id), a
    // location group and one of its places, and an employee's own location policy (a new employee and policy with it).
    TenantTable {
        name: "time_punch_positions",
        insert: "WITH pu AS (INSERT INTO time_punches (tenant_id, employee_id, punched_at, direction, source, \
                 location_verdict, flags) \
                 SELECT $1, id, TIMESTAMPTZ '2030-01-01 05:00Z' + (('x' || left(md5($2::text), 6))::bit(24)::int \
                 * interval '1 minute'), 'IN', 'SELF_WEB', 'OUTSIDE', '{OUTSIDE_FENCE}' FROM employees LIMIT 1 \
                 RETURNING tenant_id, id) \
                 INSERT INTO time_punch_positions (tenant_id, punch_id, latitude, longitude, purge_after) \
                 SELECT tenant_id, id, 24.7136, 46.6753, current_date + 30 FROM pu",
    },
    // T-0255 S1 (0117): a punch outside every window that HR accepted for a work day (a new punch with it; its
    // minute from the user id: one per runtime role).
    TenantTable {
        name: "time_punch_acceptances",
        insert: "WITH pu AS (INSERT INTO time_punches (tenant_id, employee_id, punched_at, direction, source) \
                 SELECT $1, id, TIMESTAMPTZ '2031-01-01 23:30Z' + (('x' || left(md5($2::text), 6))::bit(24)::int \
                 * interval '1 minute'), 'OUT', 'MANUAL' FROM employees LIMIT 1 RETURNING tenant_id, id) \
                 INSERT INTO time_punch_acceptances (tenant_id, punch_id, work_date, accepted_by_membership_id) \
                 SELECT tenant_id, id, DATE '2031-01-01', $3 FROM pu",
    },
    // T-0242 S4: a notice acknowledgement (version from the user id: one per runtime role) and a manual legal hold.
    TenantTable {
        name: "privacy_notice_acks",
        insert: "INSERT INTO privacy_notice_acks (tenant_id, employee_id, notice_key, text_version, channel, shown_at) \
                 SELECT $1, id, 'time.self_punch', md5($2::text), 'WEB', now() FROM employees LIMIT 1",
    },
    TenantTable {
        name: "privacy_legal_holds",
        insert: "INSERT INTO privacy_legal_holds (tenant_id, employee_id, source, reason, placed_by_membership_id) \
                 SELECT $1, id, 'MANUAL', 'Fixture case', $3 FROM employees LIMIT 1",
    },
    // T-0242 S3: a phone bound by itself to a new employee (one ACTIVE phone per employee; key hash from the user id).
    TenantTable {
        name: "time_devices",
        insert: "WITH e AS (INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
                 family_name_en, nationality, gender, hire_date, legal_entity_id) \
                 SELECT $1, 'FD' || left(md5(random()::text), 20), 'أ', 'ب', 'A', 'B', 'SAU', 'MALE', DATE '2026-01-01', id \
                 FROM legal_entities LIMIT 1 RETURNING tenant_id, id) \
                 INSERT INTO time_devices (tenant_id, employee_id, key_hash, status, origin, bound_at) \
                 SELECT tenant_id, id, sha256(convert_to($2::text, 'UTF8')), 'ACTIVE', 'FIRST_BIND', now() FROM e",
    },
    TenantTable {
        name: "time_punch_location_groups",
        insert: "INSERT INTO time_punch_location_groups (tenant_id, name_ar, name_en) \
                 VALUES ($1, 'مواقع ' || left(md5($2::text), 12), 'Sites ' || left(md5($2::text), 12))",
    },
    TenantTable {
        name: "time_punch_location_group_items",
        insert: "WITH g AS (INSERT INTO time_punch_location_groups (tenant_id, name_ar, name_en) \
                 VALUES ($1, 'قائمة ' || left(md5($2::text), 12), 'Places ' || left(md5($2::text), 12)) \
                 RETURNING tenant_id, id) \
                 INSERT INTO time_punch_location_group_items (tenant_id, group_id, work_location_id, side) \
                 SELECT g.tenant_id, g.id, l.id, 'BOTH' FROM g, work_locations l LIMIT 1",
    },
    TenantTable {
        name: "time_punch_policy_overrides",
        insert: "WITH e AS (INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
                 family_name_en, nationality, gender, hire_date, legal_entity_id) \
                 SELECT $1, 'FO' || left(md5(random()::text), 20), 'أ', 'ب', 'A', 'B', 'SAU', 'MALE', DATE '2026-01-01', id \
                 FROM legal_entities LIMIT 1 RETURNING tenant_id, id), \
                 pol AS (INSERT INTO time_policies (tenant_id, kind, name, position, applies_to_all, rules) \
                 VALUES ($1, 'PUNCH_LOCATION', 'Fixture ' || left(md5($2::text), 12), \
                 1 + (('x' || left(md5($2::text), 6))::bit(24)::int % 999), true, '{}'::jsonb) RETURNING id) \
                 INSERT INTO time_punch_policy_overrides (tenant_id, employee_id, policy_id, set_by_membership_id) \
                 SELECT e.tenant_id, e.id, pol.id, m.id FROM e, pol, user_memberships m WHERE m.tenant_id = $1 LIMIT 1",
    },
    // T-0265 S1b: the punch reminders an employee muted for himself (the employee in the same statement).
    TenantTable {
        name: "time_punch_reminder_mutes",
        insert: "WITH e AS (INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
                 family_name_en, nationality, gender, hire_date, legal_entity_id) \
                 SELECT $1, 'RM' || left(md5(random()::text), 20), 'أ', 'ب', 'A', 'B', 'SAU', 'MALE', DATE '2026-01-01', id \
                 FROM legal_entities LIMIT 1 RETURNING tenant_id, id) \
                 INSERT INTO time_punch_reminder_mutes (tenant_id, employee_id, before_start) \
                 SELECT e.tenant_id, e.id, true FROM e",
    },
    // T-0172: an employee group, and a person named in one (the group in the same statement). The names
    // derive from the user id, so the fixture can run once per runtime role.
    TenantTable {
        name: "employee_groups",
        insert: "INSERT INTO employee_groups (tenant_id, name_ar, name_en, kind) \
                 VALUES ($1, 'مجموعة ' || left(md5($2::text), 12), 'Fixture ' || left(md5($2::text), 12), 'DYNAMIC')",
    },
    TenantTable {
        name: "employee_group_people",
        insert: "WITH g AS (INSERT INTO employee_groups (tenant_id, name_ar, name_en, kind) \
                 VALUES ($1, 'قائمة ' || left(md5($2::text), 12), 'List ' || left(md5($2::text), 12), 'STATIC') \
                 RETURNING tenant_id, id) \
                 INSERT INTO employee_group_people (tenant_id, group_id, employee_id, mode) \
                 SELECT g.tenant_id, g.id, e.id, 'INCLUDE' FROM g, employees e LIMIT 1",
    },
    // T-0240: an extra manager of a group (the group in the same statement).
    TenantTable {
        name: "employee_group_managers",
        insert: "WITH g AS (INSERT INTO employee_groups (tenant_id, name_ar, name_en, kind) \
                 VALUES ($1, 'مدراء ' || left(md5($2::text), 12), 'Managed ' || left(md5($2::text), 12), 'STATIC') \
                 RETURNING tenant_id, id) \
                 INSERT INTO employee_group_managers (tenant_id, group_id, employee_id) \
                 SELECT g.tenant_id, g.id, e.id FROM g, employees e LIMIT 1",
    },
    TenantTable {
        name: "time_punches",
        insert: "INSERT INTO time_punches (tenant_id, employee_id, punched_at, direction, source) \
                 SELECT $1, id, TIMESTAMPTZ '2030-01-01 00:00Z' + (('x' || left(md5($2::text), 6))::bit(24)::int) \
                 * interval '1 second', 'IN', 'MANUAL' FROM employees LIMIT 1",
    },
    TenantTable {
        name: "time_shift_assignments",
        insert: "WITH s AS (INSERT INTO time_shifts (tenant_id, code, name_ar, name_en, start_time, end_time, work_days) \
                 VALUES ($1, 'FXA_' || upper(left(md5($2::text), 12)), 'وردية', 'Fixture shift', TIME '08:00', \
                 TIME '17:00', '{1}') RETURNING tenant_id, id) \
                 INSERT INTO time_shift_assignments (tenant_id, shift_id, employee_id, effective_from) \
                 SELECT s.tenant_id, s.id, e.id, DATE '2026-01-01' FROM s, employees e LIMIT 1",
    },
    // T-0144: a pattern period (its shift in the same statement) and a special case.
    TenantTable {
        name: "time_shift_periods",
        insert: "WITH s AS (INSERT INTO time_shifts (tenant_id, code, name_ar, name_en, start_time, end_time, work_days) \
                 VALUES ($1, 'FXP_' || upper(left(md5($2::text), 12)), 'وردية', 'Fixture shift', TIME '08:00', \
                 TIME '17:00', '{1}') RETURNING tenant_id, id) \
                 INSERT INTO time_shift_periods (tenant_id, shift_id, weekday, seq, start_time, end_time, ends_next_day) \
                 SELECT s.tenant_id, s.id, 1, 1, TIME '08:00', TIME '17:00', false FROM s",
    },
    TenantTable {
        name: "time_employee_rules",
        insert: "INSERT INTO time_employee_rules (tenant_id, employee_id, punch_exempt, ramadan_reduced, effective_from, \
                 reason_code) SELECT $1, id, true, false, DATE '2030-01-01', 'SENIOR' FROM employees LIMIT 1",
    },
    TenantTable {
        name: "time_shifts",
        insert: "INSERT INTO time_shifts (tenant_id, code, name_ar, name_en, start_time, end_time, work_days) \
                 VALUES ($1, 'FX_' || upper(left(md5($2::text), 12)), 'وردية', 'Fixture shift', TIME '08:00', \
                 TIME '17:00', '{1,2,3}')",
    },
    // T-0180: remembered entry names; the key derives from the user id.
    TenantTable {
        name: "payroll_entry_names",
        insert: "INSERT INTO payroll_entry_names (tenant_id, kind, name_ar, match_key) \
                 VALUES ($1, 'DEDUCTION', 'عجز', 'fx ' || md5($2::text))",
    },
    // T-0280 S2: an allowance of the company's list and what it changed about a ready type.
    TenantTable {
        name: "payroll_allowances",
        insert: "INSERT INTO payroll_allowances (tenant_id, code, name_ar) \
                 VALUES ($1, 'FXA_' || upper(left(md5($2::text), 12)), 'بدل')",
    },
    TenantTable {
        name: "payroll_ready_entry_types",
        insert: "INSERT INTO payroll_ready_entry_types (tenant_id, kind, code, stopped_at) \
                 VALUES ($1, 'DEDUCTION', 'FXR_' || upper(left(md5($2::text), 12)), now())",
    },
    // T-0282: one ticket policy per company, so the fixture upserts (the seeded row exists); a cost the same way.
    TenantTable {
        name: "payroll_ticket_policies",
        insert: "INSERT INTO payroll_ticket_policies (tenant_id, pays) VALUES ($1, 'BY_CONTRACT') \
                 ON CONFLICT (tenant_id) DO UPDATE SET pays = EXCLUDED.pays",
    },
    TenantTable {
        name: "payroll_ticket_costs",
        insert: "INSERT INTO payroll_ticket_costs (tenant_id, nationality, amount) VALUES ($1, 'EGY', 100) \
                 ON CONFLICT (tenant_id, nationality) DO UPDATE SET amount = EXCLUDED.amount",
    },
    // T-0283 (0136): names from the user id; the employee of a policy is a new one, since he has one policy at most.
    TenantTable {
        name: "payroll_trip_cities",
        insert: "INSERT INTO payroll_trip_cities (tenant_id, name, name_key) VALUES ($1, 'qa ' || $2::text, 'qa ' || $2::text)",
    },
    TenantTable {
        name: "payroll_trip_policies",
        insert: "INSERT INTO payroll_trip_policies (tenant_id, name, name_key) VALUES ($1, 'qa ' || $2::text, 'qa ' || $2::text)",
    },
    TenantTable {
        name: "payroll_trip_policy_destinations",
        insert: "WITH p AS (INSERT INTO payroll_trip_policies (tenant_id, name, name_key) \
                 VALUES ($1, 'qa dest ' || $2::text, 'qa dest ' || $2::text) RETURNING tenant_id, id) \
                 INSERT INTO payroll_trip_policy_destinations (tenant_id, policy_id, city_id, position, travel_days, \
                 accommodation, transport, food) SELECT p.tenant_id, p.id, c.id, 1, 1, 100, 100, 100 \
                 FROM p, payroll_trip_cities c LIMIT 1",
    },
    TenantTable {
        name: "payroll_trip_policy_employees",
        insert: "WITH p AS (INSERT INTO payroll_trip_policies (tenant_id, name, name_key) \
                 VALUES ($1, 'qa emp ' || $2::text, 'qa emp ' || $2::text) RETURNING tenant_id, id), \
                 e AS (INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
                 family_name_en, nationality, gender, hire_date, legal_entity_id) \
                 SELECT $1, 'trip_' || left(md5($2::text), 12), 'أ', 'ب', 'A', 'B', 'SAU', 'MALE', DATE '2026-01-01', id \
                 FROM legal_entities LIMIT 1 RETURNING id) \
                 INSERT INTO payroll_trip_policy_employees (tenant_id, policy_id, employee_id) \
                 SELECT p.tenant_id, p.id, e.id FROM p, e",
    },
    // T-0270 (0173): a trip, and the days of the seed trip, which has its one row already (see OWN_INSERT_REFUSED).
    TenantTable {
        name: "payroll_trips",
        insert: "INSERT INTO payroll_trips (tenant_id, employee_id, city_id, first_day, last_day, purpose, accommodation, \
                 transport, food, requested_by_membership_id) SELECT $1, e.id, c.id, DATE '2030-01-01', DATE '2030-01-03', \
                 left('qa ' || $2::text, 300), true, false, true, $3 FROM employees e, payroll_trip_cities c LIMIT 1",
    },
    TenantTable {
        name: "time_trip_days",
        insert: "INSERT INTO time_trip_days (tenant_id, employee_id, trip_id, first_day, last_day) \
                 SELECT $1, t.employee_id, t.id, t.first_day, t.last_day FROM payroll_trips t \
                 WHERE $2::uuid IS NOT NULL AND $3::uuid IS NOT NULL LIMIT 1",
    },
    // T-0297 (0175): the tickets of another year than the seed's.
    TenantTable {
        name: "payroll_ticket_requests",
        insert: "INSERT INTO payroll_ticket_requests (tenant_id, employee_id, year, family_members, requested_by_membership_id) \
                 SELECT $1, e.id, 2030, 1, $3 FROM employees e WHERE $2::uuid IS NOT NULL LIMIT 1",
    },
    // T-0288 (0154): a month of its own for each row, as a group has one window a month.
    TenantTable {
        name: "payroll_pay_group_windows",
        insert: "INSERT INTO payroll_pay_group_windows (tenant_id, pay_group_id, month, ends_on) \
                 SELECT $1, g.id, m.month, m.month + 9 FROM (SELECT id FROM payroll_pay_groups LIMIT 1) g, \
                 (SELECT (DATE '2031-01-01' + (abs(hashtext($2::text)) % 20000) * interval '1 month')::date AS month) m",
    },
    // T-0285 (0150): each number of hours exists once per company, so a free one is taken; the employee is a new one.
    TenantTable {
        name: "payroll_hour_policies",
        insert: "INSERT INTO payroll_hour_policies (tenant_id, name_ar, name_ar_key, hours) \
                 SELECT $1, 'qa ' || $2::text, 'qa ' || $2::text, \
                 (SELECT min(h) FROM generate_series(3, 12) h WHERE NOT EXISTS (SELECT 1 FROM payroll_hour_policies o \
                 WHERE o.tenant_id = $1 AND o.hours = h))",
    },
    TenantTable {
        name: "payroll_hour_policy_employees",
        insert: "WITH p AS (INSERT INTO payroll_hour_policies (tenant_id, name_ar, name_ar_key, hours) \
                 SELECT $1, 'qa emp ' || $2::text, 'qa emp ' || $2::text, \
                 (SELECT min(h) FROM generate_series(3, 12) h WHERE NOT EXISTS (SELECT 1 FROM payroll_hour_policies o \
                 WHERE o.tenant_id = $1 AND o.hours = h)) \
                 RETURNING tenant_id, id), \
                 e AS (INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
                 family_name_en, nationality, gender, hire_date, legal_entity_id) \
                 SELECT $1, 'hour_' || left(md5($2::text), 12), 'أ', 'ب', 'A', 'B', 'SAU', 'MALE', DATE '2026-01-01', id \
                 FROM legal_entities LIMIT 1 RETURNING id) \
                 INSERT INTO payroll_hour_policy_employees (tenant_id, policy_id, employee_id) \
                 SELECT p.tenant_id, p.id, e.id FROM p, e",
    },
    // T-0121 payroll tables: dates derive from the user id (unique per runtime role); the run of
    // an entry / payslip is created in the same statement.
    TenantTable {
        name: "payroll_gosi_rates",
        insert: "INSERT INTO payroll_gosi_rates (tenant_id, regime, effective_from, employee_rate_bp, employer_rate_bp, \
                 max_wage) VALUES ($1, 'NON_SAUDI', DATE '2030-01-01' + (('x' || left(md5($2::text), 6))::bit(24)::int % 3000), \
                 0, 200, 4500000)",
    },
    TenantTable {
        name: "payroll_pay_components",
        insert: "INSERT INTO payroll_pay_components (tenant_id, employee_id, code, name_ar, name_en, amount, effective_from) \
                 SELECT $1, id, 'FIXTURE', 'بدل', 'Fixture', 100, DATE '2026-01-01' FROM employees LIMIT 1",
    },
    // T-0229: one decision in force per employee, so each brings its own.
    TenantTable {
        name: "payroll_court_decisions",
        insert: "WITH e AS (INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
                 family_name_en, nationality, gender, hire_date, legal_entity_id) \
                 SELECT $1, 'cd_' || left(md5($2::text), 10), 'أ', 'ب', 'Fixture', 'Employee', 'SAU', 'MALE', \
                 DATE '2020-01-01', id FROM legal_entities LIMIT 1 RETURNING tenant_id, id) \
                 INSERT INTO payroll_court_decisions (tenant_id, employee_id, reference, decided_on, share_bp, \
                 created_by_membership_id) SELECT tenant_id, id, 'SYN-1', DATE '2026-01-01', 6000, $3 FROM e",
    },
    TenantTable {
        name: "payroll_difference_consents",
        insert: "INSERT INTO payroll_difference_consents (tenant_id, employee_id, month, amount, difference_ids, consent_on, \
                 created_by_membership_id) SELECT $1, id, DATE '2026-01-01', -100, ARRAY[$2::uuid], DATE '2026-02-01', $3 \
                 FROM employees LIMIT 1",
    },
    // T-0203: the corrected payslip and its run are created in the same statement.
    TenantTable {
        name: "payroll_payslip_corrections",
        insert: "WITH r AS (INSERT INTO payroll_runs (tenant_id, legal_entity_id, period_start, period_end) \
                 SELECT $1, id, DATE '2070-01-01' + (('x' || left(md5($2::text), 6))::bit(24)::int % 3000), DATE '2080-01-01' \
                 FROM legal_entities LIMIT 1 RETURNING tenant_id, id), \
                 p AS (INSERT INTO payroll_payslips (tenant_id, run_id, employee_id, employee_code, days_in_period, \
                 employed_days, gross_amount, deduction_amount, net_amount, employer_contribution, lines, facts) \
                 SELECT r.tenant_id, r.id, e.id, e.employee_code, 30, 30, 100, 0, 100, 0, '[]', '{}' FROM r, employees e LIMIT 1 \
                 RETURNING tenant_id, run_id, employee_id) \
                 INSERT INTO payroll_payslip_corrections (tenant_id, run_id, employee_id, seq, wrong_lines, right_lines, net_difference, \
                 employer_difference, reason, created_by_membership_id) \
                 SELECT tenant_id, run_id, employee_id, 1, '[]', '[]', 100, 0, 'Synthetic reason', $3 FROM p",
    },
    // T-0244 S2: the copy of a payslip of a reopened run; its run is created in the same statement.
    // T-0244 S4 follow-ups (0107): a payslip file needs its operation (with its job), an employee and a file of the
    // same tenant (composite FKs): the fixture creates the operation and the file first.
    TenantTable {
        name: "payroll_payslip_files",
        insert: "WITH j AS (INSERT INTO jobs (tenant_id, kind) VALUES ($1, 'fixture.operation') RETURNING tenant_id, id), \
                 o AS (INSERT INTO async_operations (tenant_id, kind, idempotency_key, subject_id, \
                 requested_by_membership_id, job_id) SELECT tenant_id, 'fixture.operation', gen_random_uuid(), \
                 gen_random_uuid(), $3, id FROM j RETURNING tenant_id, id), \
                 f AS (INSERT INTO files (tenant_id, owner_type, owner_id, file_name, content_type, size_bytes, sha256, \
                 uploaded_by_membership_id) VALUES ($1, 'fixture', gen_random_uuid(), 'fixture.pdf', 'application/pdf', \
                 10, sha256('fixture'::bytea), $3) RETURNING tenant_id, id) \
                 INSERT INTO payroll_payslip_files (tenant_id, operation_id, run_id, employee_id, employee_code, file_id, \
                 owner_ref, run_calculated_at, made_while_locked) \
                 SELECT o.tenant_id, o.id, gen_random_uuid(), e.id, e.employee_code, f.id, gen_random_uuid(), now(), false \
                 FROM o, f, employees e LIMIT 1",
    },
    TenantTable {
        name: "payroll_reopened_payslips",
        insert: "WITH r AS (INSERT INTO payroll_runs (tenant_id, legal_entity_id, period_start, period_end) \
                 SELECT $1, id, DATE '2085-01-01' + (('x' || left(md5($2::text), 6))::bit(24)::int % 3000), DATE '2095-01-01' \
                 FROM legal_entities LIMIT 1 RETURNING tenant_id, id) \
                 INSERT INTO payroll_reopened_payslips (tenant_id, run_id, reopen_count, employee_id, employee_code, \
                 gross_amount, deduction_amount, net_amount, employer_contribution, lines, facts, locked_at) \
                 SELECT r.tenant_id, r.id, 1, e.id, e.employee_code, 100, 0, 100, 0, '[]', '{}', now() \
                 FROM r, employees e LIMIT 1",
    },
    // T-0150: the seeded run is locked and its one payslip was paid and undone, so it is free again.
    TenantTable {
        name: "payroll_payment_events",
        insert: "INSERT INTO payroll_payment_events (tenant_id, place_id, run_id, employee_id, seq, kind, reason, \
                 by_membership_id) \
                 SELECT $1, id, run_id, employee_id, 9, 'UNDONE', 'Synthetic reason', $3 FROM payroll_salary_places LIMIT 1",
    },
    TenantTable {
        name: "payroll_salary_places",
        insert: "INSERT INTO payroll_salary_places (tenant_id, run_id, employee_id, amount, state, paid_on, method, reference) \
                 SELECT $1, run_id, employee_id, net_amount, 'HANDED_OVER', DATE '2026-04-01', 'BANK_TRANSFER', 'TRX-1' \
                 FROM payroll_payslips LIMIT 1",
    },
    // T-0261 (0177): a prepared transfer of the locked run, and one that has its payslip.
    TenantTable {
        name: "payroll_transfers",
        insert: "INSERT INTO payroll_transfers (tenant_id, number, run_id, way, state, recorded_singly, created_by_membership_id) \
                 SELECT $1, 1 + abs(hashtext($2::text)::bigint), r.id, 'DIRECT', 'PREPARED', true, m.id \
                 FROM payroll_runs r, user_memberships m WHERE r.payments_tracked LIMIT 1",
    },
    TenantTable {
        name: "payroll_transfer_people",
        insert: "WITH s AS (SELECT run_id, employee_id, id, net_amount FROM payroll_payslips LIMIT 1), \
                 t AS (INSERT INTO payroll_transfers (tenant_id, number, run_id, way, state, recorded_singly, created_by_membership_id) \
                 SELECT $1, 1 + abs(hashtext($2::text)::bigint), s.run_id, 'DIRECT', 'PREPARED', true, m.id \
                 FROM s, user_memberships m LIMIT 1 RETURNING tenant_id, id) \
                 INSERT INTO payroll_transfer_people (tenant_id, transfer_id, run_id, employee_id, payslip_id, amount) \
                 SELECT t.tenant_id, t.id, s.run_id, s.employee_id, s.id, s.net_amount FROM t, s",
    },
    // T-0244 S7: a payslip left out of its own run (run and payslip in the same statement), and a hold of an employee
    // of its own (one open hold per employee).
    TenantTable {
        name: "payroll_run_exclusions",
        insert: "WITH r AS (INSERT INTO payroll_runs (tenant_id, legal_entity_id, period_start, period_end) \
                 SELECT $1, id, DATE '2090-01-01' + (('x' || left(md5($2::text), 6))::bit(24)::int % 3000), DATE '2100-01-01' \
                 FROM legal_entities LIMIT 1 RETURNING tenant_id, id), \
                 p AS (INSERT INTO payroll_payslips (tenant_id, run_id, employee_id, employee_code, days_in_period, \
                 employed_days, gross_amount, deduction_amount, net_amount, employer_contribution, lines, facts) \
                 SELECT r.tenant_id, r.id, e.id, e.employee_code, 30, 30, 0, 0, 0, 0, '[]', '{}' FROM r, employees e LIMIT 1 \
                 RETURNING tenant_id, run_id, employee_id) \
                 INSERT INTO payroll_run_exclusions (tenant_id, run_id, employee_id, reason_code) \
                 SELECT tenant_id, run_id, employee_id, 'NET_ZERO' FROM p",
    },
    // T-0244 S5 safeguards (0105): what a skipped month gave back, with its own run in the same statement.
    TenantTable {
        name: "payroll_skip_items",
        insert: "WITH r AS (INSERT INTO payroll_runs (tenant_id, legal_entity_id, period_start, period_end) \
                 SELECT $1, id, DATE '2110-01-01' + (('x' || left(md5($2::text), 6))::bit(24)::int % 3000), DATE '2120-01-01' \
                 FROM legal_entities LIMIT 1 RETURNING tenant_id, id) \
                 INSERT INTO payroll_skip_items (tenant_id, run_id, skipped_at, kind, item_id, employee_id, amount) \
                 SELECT r.tenant_id, r.id, now(), 'LOAN_INSTALLMENT', gen_random_uuid(), e.id, 100 \
                 FROM r, employees e LIMIT 1",
    },
    // T-0250 S1 (0110): a pay group of the tenant's legal entity (name from the user id), and a member of a new one.
    TenantTable {
        name: "payroll_pay_groups",
        insert: "INSERT INTO payroll_pay_groups (tenant_id, legal_entity_id, name_ar) \
                 SELECT $1, id, 'qa ' || $2::text FROM legal_entities LIMIT 1",
    },
    TenantTable {
        name: "payroll_pay_group_members",
        insert: "WITH g AS (INSERT INTO payroll_pay_groups (tenant_id, legal_entity_id, name_ar) \
                 SELECT $1, id, 'qa ' || $2::text FROM legal_entities LIMIT 1 RETURNING tenant_id, legal_entity_id, id) \
                 INSERT INTO payroll_pay_group_members (tenant_id, employee_id, legal_entity_id, pay_group_id, from_month) \
                 SELECT g.tenant_id, e.id, g.legal_entity_id, g.id, \
                        (DATE '2110-01-01' + make_interval(months => ('x' || left(md5($2::text), 6))::bit(24)::int % 3000))::date \
                 FROM g, employees e LIMIT 1",
    },
    // T-0250 S3 (0127): a payroll manager of a new pay group.
    TenantTable {
        name: "payroll_pay_group_managers",
        insert: "WITH g AS (INSERT INTO payroll_pay_groups (tenant_id, legal_entity_id, name_ar) \
                 SELECT $1, id, 'qa mgr ' || $2::text FROM legal_entities LIMIT 1 RETURNING tenant_id, id) \
                 INSERT INTO payroll_pay_group_managers (tenant_id, pay_group_id, membership_id, role, \
                 created_by_membership_id) SELECT g.tenant_id, g.id, $3, 'RUN_VIEWER', $3 FROM g",
    },
    // T-0251 S1 (0114): what a new pay group states about the payroll calculation (the company row is the seeded one).
    TenantTable {
        name: "payroll_calculation_settings",
        insert: "WITH g AS (INSERT INTO payroll_pay_groups (tenant_id, legal_entity_id, name_ar) \
                 SELECT $1, id, 'qa calc ' || $2::text FROM legal_entities LIMIT 1 RETURNING tenant_id, id) \
                 INSERT INTO payroll_calculation_settings (tenant_id, pay_group_id, day_basis) \
                 SELECT g.tenant_id, g.id, 'DAYS_30' FROM g",
    },
    // T-0280 S3a (0131): how a new pay group works out an allowance (the company row is the seeded one).
    TenantTable {
        name: "payroll_item_settings",
        insert: "WITH g AS (INSERT INTO payroll_pay_groups (tenant_id, legal_entity_id, name_ar) \
                 SELECT $1, id, 'qa item ' || $2::text FROM legal_entities LIMIT 1 RETURNING tenant_id, id) \
                 INSERT INTO payroll_item_settings (tenant_id, pay_group_id, item_kind, item_code, calculation) \
                 SELECT g.tenant_id, g.id, 'ALLOWANCE', 'TRANSPORT', 'FIXED_AMOUNT' FROM g",
    },
    TenantTable {
        name: "payroll_salary_holds",
        insert: "WITH e AS (INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
                 family_name_en, nationality, gender, hire_date, legal_entity_id) \
                 SELECT $1, 'sh_' || left(md5($2::text), 10), 'أ', 'ب', 'Fixture', 'Employee', 'SAU', 'MALE', \
                 DATE '2020-01-01', id FROM legal_entities LIMIT 1 RETURNING tenant_id, id) \
                 INSERT INTO payroll_salary_holds (tenant_id, employee_id, from_month, reason_code, document_reference, \
                 share_bp, debt_kind, reason, created_by_membership_id) \
                 SELECT tenant_id, id, DATE '2026-01-01', 'COURT_ORDER', 'SYN-COURT-1', 2500, 'OTHER', 'Synthetic hold reason', $3 \
                 FROM e",
    },
    TenantTable {
        name: "payroll_payslips",
        insert: "WITH r AS (INSERT INTO payroll_runs (tenant_id, legal_entity_id, period_start, period_end) \
                 SELECT $1, id, DATE '2050-01-01' + (('x' || left(md5($2::text), 6))::bit(24)::int % 3000), DATE '2060-01-01' \
                 FROM legal_entities LIMIT 1 RETURNING tenant_id, id) \
                 INSERT INTO payroll_payslips (tenant_id, run_id, employee_id, employee_code, days_in_period, employed_days, \
                 gross_amount, deduction_amount, net_amount, employer_contribution, lines, facts) \
                 SELECT r.tenant_id, r.id, e.id, e.employee_code, 30, 30, 100, 0, 100, 0, '[]', '{}' FROM r, employees e LIMIT 1",
    },
    TenantTable {
        name: "payroll_run_entries",
        insert: "WITH r AS (INSERT INTO payroll_runs (tenant_id, legal_entity_id, period_start, period_end) \
                 SELECT $1, id, DATE '2040-01-01' + (('x' || left(md5($2::text), 6))::bit(24)::int % 3000), DATE '2060-01-01' \
                 FROM legal_entities LIMIT 1 RETURNING tenant_id, id) \
                 INSERT INTO payroll_run_entries (tenant_id, run_id, employee_id, kind, code, amount) \
                 SELECT r.tenant_id, r.id, e.id, 'ADDITION', 'BONUS', 100 FROM r, employees e LIMIT 1",
    },
    // T-0280 S5 (0141): a note on a person in a run.
    TenantTable {
        name: "payroll_run_notes",
        insert: "WITH r AS (INSERT INTO payroll_runs (tenant_id, legal_entity_id, period_start, period_end) \
                 SELECT $1, id, DATE '2070-01-01' + (('x' || left(md5($2::text), 6))::bit(24)::int % 3000), DATE '2090-01-01' \
                 FROM legal_entities LIMIT 1 RETURNING tenant_id, id) \
                 INSERT INTO payroll_run_notes (tenant_id, run_id, employee_id, body, created_by_membership_id) \
                 SELECT r.tenant_id, r.id, e.id, 'Synthetic', m.id FROM r, employees e, user_memberships m LIMIT 1",
    },
    // T-0280 S7 (0167): what was decided about somebody who joined in a month whose run was locked without him.
    TenantTable {
        name: "payroll_late_joiners",
        insert: "WITH r AS (INSERT INTO payroll_runs (tenant_id, legal_entity_id, period_start, period_end) \
                 SELECT $1, id, DATE '2100-01-01' + (('x' || left(md5($2::text), 6))::bit(24)::int % 3000), DATE '2120-01-01' \
                 FROM legal_entities LIMIT 1 RETURNING tenant_id, id), \
                 m AS (SELECT (DATE '1900-01-01' + (('x' || left(md5($2::text), 6))::bit(24)::int % 3000) * interval '1 month')::date AS month) \
                 INSERT INTO payroll_late_joiners (tenant_id, run_id, employee_id, month_start, decided_in_month, joined_on, decision, amount, items, employed_days, decided_by_membership_id) \
                 SELECT r.tenant_id, r.id, e.id, m.month, (m.month + interval '1 month')::date, m.month, 'PAY', 100, '[]', 30, u.id \
                 FROM r, m, employees e, user_memberships u LIMIT 1",
    },
    // T-0294 (0178): a locked payslip that HR left as it was paid.
    TenantTable {
        name: "payroll_late_leave_left",
        insert: "WITH r AS (INSERT INTO payroll_runs (tenant_id, legal_entity_id, period_start, period_end) \
                 SELECT $1, id, DATE '2130-01-01' + (('x' || left(md5($2::text), 6))::bit(24)::int % 3000), DATE '2150-01-01' \
                 FROM legal_entities LIMIT 1 RETURNING tenant_id, id) \
                 INSERT INTO payroll_late_leave_left (tenant_id, run_id, employee_id, days_x100, amount, facts_digest, reason, left_by_membership_id) \
                 SELECT r.tenant_id, r.id, e.id, 100, -100, repeat('a', 64), 'Synthetic reason', u.id \
                 FROM r, employees e, user_memberships u LIMIT 1",
    },
    // T-0280 S3m-3 (0148): an amount of a run that was paid by hand.
    TenantTable {
        name: "payroll_outside_payments",
        insert: "WITH r AS (INSERT INTO payroll_runs (tenant_id, legal_entity_id, period_start, period_end) \
                 SELECT $1, id, DATE '2080-01-01' + (('x' || left(md5($2::text), 6))::bit(24)::int % 3000), DATE '2099-01-01' \
                 FROM legal_entities LIMIT 1 RETURNING tenant_id, id) \
                 INSERT INTO payroll_outside_payments (tenant_id, run_id, employee_id, code, amount, paid_on, idempotency_key, recorded_by_membership_id) \
                 SELECT r.tenant_id, r.id, e.id, 'BONUS', 100, DATE '2026-01-31', gen_random_uuid(), m.id \
                 FROM r, employees e, user_memberships m LIMIT 1",
    },
    // T-0280 S5 (0147): what the last file of entries of a run did.
    TenantTable {
        name: "payroll_run_entry_files",
        insert: "WITH r AS (INSERT INTO payroll_runs (tenant_id, legal_entity_id, period_start, period_end) \
                 SELECT $1, id, DATE '2070-01-01' + (('x' || left(md5($2::text), 6))::bit(24)::int % 3000), DATE '2090-01-01' \
                 FROM legal_entities LIMIT 1 RETURNING tenant_id, id) \
                 INSERT INTO payroll_run_entry_files (tenant_id, run_id, saved_by_membership_id, saved, already_saved, refused) \
                 SELECT r.tenant_id, r.id, m.id, 1, 0, 0 FROM r, user_memberships m LIMIT 1",
    },
    TenantTable {
        name: "payroll_runs",
        insert: "INSERT INTO payroll_runs (tenant_id, legal_entity_id, period_start, period_end) \
                 SELECT $1, id, DATE '2030-01-01' + (('x' || left(md5($2::text), 6))::bit(24)::int % 3000), DATE '2060-01-01' \
                 FROM legal_entities LIMIT 1",
    },
    // T-0122 loans + end of service: the rules date derives from the user id; a settlement gets
    // its own employee in the same statement (one open settlement per employee); an installment's
    // loan is created in the same statement.
    TenantTable {
        name: "eos_rules",
        insert: "INSERT INTO eos_rules (tenant_id, effective_from, rules) \
                 VALUES ($1, DATE '2030-01-01' + (('x' || left(md5($2::text), 6))::bit(24)::int % 3000), '{}')",
    },
    // T-0290 (0160): a correction of a version, its version in the same statement.
    TenantTable {
        name: "eos_rule_corrections",
        insert: "WITH v AS (INSERT INTO eos_rules (tenant_id, effective_from, rules) \
                 VALUES ($1, DATE '2040-01-01' + (('x' || left(md5($2::text), 6))::bit(24)::int % 3000), '{}') \
                 RETURNING tenant_id, id) \
                 INSERT INTO eos_rule_corrections (tenant_id, rules_id, seq, rules, reason, created_by_membership_id) \
                 SELECT v.tenant_id, v.id, 1, '{}', 'Synthetic reason', m.id FROM v, user_memberships m LIMIT 1",
    },
    TenantTable {
        name: "eos_settlements",
        insert: "WITH e AS (INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
                 family_name_en, nationality, gender, hire_date, legal_entity_id) \
                 SELECT $1, 'fx_' || left(md5($2::text), 10), 'أ', 'ب', 'Fixture', 'Employee', 'SAU', 'MALE', \
                 DATE '2020-01-01', id FROM legal_entities LIMIT 1 RETURNING tenant_id, id) \
                 INSERT INTO eos_settlements (tenant_id, employee_id, termination_type, last_working_day, service_days, \
                 wage_base, award_amount, leave_encashment, loan_deduction, net_amount, calculation) \
                 SELECT tenant_id, id, 'RESIGNATION', DATE '2026-12-31', 2557, 100, 0, 0, 0, 0, '{}' FROM e",
    },
    // T-0290 S-C (0156): the company's one row of settlement settings, and what leave pay is counted on in a new pay group.
    TenantTable {
        name: "eos_settlement_settings",
        insert: "INSERT INTO eos_settlement_settings (tenant_id, advance_min_days, updated_by_membership_id) VALUES ($1, 5, $3) \
                 ON CONFLICT (tenant_id) DO UPDATE SET advance_min_days = EXCLUDED.advance_min_days",
    },
    TenantTable {
        name: "eos_group_leave_pay",
        insert: "WITH g AS (INSERT INTO payroll_pay_groups (tenant_id, legal_entity_id, name_ar) \
                 SELECT $1, id, 'qa leave pay ' || $2::text FROM legal_entities LIMIT 1 RETURNING tenant_id, id) \
                 INSERT INTO eos_group_leave_pay (tenant_id, pay_group_id, basis, updated_by_membership_id) \
                 SELECT g.tenant_id, g.id, 'FULL', $3 FROM g",
    },
    TenantTable {
        name: "eos_settlement_formulas",
        insert: "WITH g AS (INSERT INTO payroll_pay_groups (tenant_id, legal_entity_id, name_ar) \
                 SELECT $1, id, 'qa formulas ' || $2::text FROM legal_entities LIMIT 1 RETURNING tenant_id, id) \
                 INSERT INTO eos_settlement_formulas (tenant_id, pay_group_id, formula, effective_from, seq, created_by_membership_id) \
                 SELECT g.tenant_id, g.id, 'AWARD', DATE '2026-01-01', 1, $3 FROM g",
    },
    // T-0290 S-G (0158): what hangs on a DRAFT settlement, made in the same statement.
    TenantTable {
        name: "eos_settlement_entries",
        insert: "WITH e AS (INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
                 family_name_en, nationality, gender, hire_date, legal_entity_id) \
                 SELECT $1, 'fen_' || left(md5($2::text), 10), 'أ', 'ب', 'Fixture', 'Employee', 'SAU', 'MALE', \
                 DATE '2020-01-01', id FROM legal_entities LIMIT 1 RETURNING tenant_id, id), \
                 s AS (INSERT INTO eos_settlements (tenant_id, employee_id, termination_type, last_working_day, service_days, \
                 wage_base, award_amount, leave_encashment, loan_deduction, net_amount, calculation) \
                 SELECT tenant_id, id, 'RESIGNATION', DATE '2026-12-31', 2557, 100, 0, 0, 0, 0, '{}' FROM e RETURNING tenant_id, id) \
                 INSERT INTO eos_settlement_entries (tenant_id, settlement_id, kind, code, name_ar, amount, note, idempotency_key, created_by_membership_id) \
                 SELECT s.tenant_id, s.id, 'ADDITION', 'SYNTHETIC', 'إضافة', 100, left($2::text, 8), gen_random_uuid(), $3 FROM s",
    },
    // T-0290 (0181): the request an addition pays.
    TenantTable {
        name: "eos_settlement_requests",
        insert: "WITH e AS (INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
                 family_name_en, nationality, gender, hire_date, legal_entity_id) \
                 SELECT $1, 'frq_' || left(md5($2::text), 10), 'أ', 'ب', 'Fixture', 'Employee', 'SAU', 'MALE', \
                 DATE '2020-01-01', id FROM legal_entities LIMIT 1 RETURNING tenant_id, id), \
                 s AS (INSERT INTO eos_settlements (tenant_id, employee_id, termination_type, last_working_day, service_days, \
                 wage_base, award_amount, leave_encashment, loan_deduction, net_amount, calculation) \
                 SELECT tenant_id, id, 'RESIGNATION', DATE '2026-12-31', 2557, 100, 0, 0, 0, 0, '{}' FROM e RETURNING tenant_id, id), \
                 n AS (INSERT INTO eos_settlement_entries (tenant_id, settlement_id, kind, code, name_ar, amount, note, idempotency_key, created_by_membership_id) \
                 SELECT s.tenant_id, s.id, 'ADDITION', 'SYNTHETIC', 'إضافة', 100, left($2::text, 8), gen_random_uuid(), $3 FROM s \
                 RETURNING tenant_id, settlement_id, id) \
                 INSERT INTO eos_settlement_requests (tenant_id, settlement_id, entry_id, request_kind, request_id, first_day, last_day) \
                 SELECT tenant_id, settlement_id, id, 'BUSINESS_TRIP', gen_random_uuid(), DATE '2026-12-01', DATE '2026-12-02' FROM n",
    },
    TenantTable {
        name: "eos_settlement_edits",
        insert: "WITH e AS (INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
                 family_name_en, nationality, gender, hire_date, legal_entity_id) \
                 SELECT $1, 'fed_' || left(md5($2::text), 10), 'أ', 'ب', 'Fixture', 'Employee', 'SAU', 'MALE', \
                 DATE '2020-01-01', id FROM legal_entities LIMIT 1 RETURNING tenant_id, id), \
                 s AS (INSERT INTO eos_settlements (tenant_id, employee_id, termination_type, last_working_day, service_days, \
                 wage_base, award_amount, leave_encashment, loan_deduction, net_amount, calculation) \
                 SELECT tenant_id, id, 'RESIGNATION', DATE '2026-12-31', 2557, 100, 0, 0, 0, 0, '{}' FROM e RETURNING tenant_id, id) \
                 INSERT INTO eos_settlement_edits (tenant_id, settlement_id, part, calculated, amount, reason, edited_by_membership_id) \
                 SELECT s.tenant_id, s.id, 'AWARD', 100, 90, left('Synthetic reason ' || left($2::text, 8), 300), $3 FROM s",
    },
    TenantTable {
        name: "eos_settlement_remarks",
        insert: "WITH e AS (INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
                 family_name_en, nationality, gender, hire_date, legal_entity_id) \
                 SELECT $1, 'fre_' || left(md5($2::text), 10), 'أ', 'ب', 'Fixture', 'Employee', 'SAU', 'MALE', \
                 DATE '2020-01-01', id FROM legal_entities LIMIT 1 RETURNING tenant_id, id), \
                 s AS (INSERT INTO eos_settlements (tenant_id, employee_id, termination_type, last_working_day, service_days, \
                 wage_base, award_amount, leave_encashment, loan_deduction, net_amount, calculation) \
                 SELECT tenant_id, id, 'RESIGNATION', DATE '2026-12-31', 2557, 100, 0, 0, 0, 0, '{}' FROM e RETURNING tenant_id, id) \
                 INSERT INTO eos_settlement_remarks (tenant_id, settlement_id, body, idempotency_key, created_by_membership_id) \
                 SELECT s.tenant_id, s.id, left(left($2::text, 8), 300), gen_random_uuid(), $3 FROM s",
    },
    // T-0290 S-SHEET (0170): one waits per settlement, so the row gets a settlement of a new employee.
    TenantTable {
        name: "eos_settlement_sheets",
        insert: "WITH e AS (INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
                 family_name_en, nationality, gender, hire_date, legal_entity_id) \
                 SELECT $1, 'fre_' || left(md5($2::text), 10), 'أ', 'ب', 'Fixture', 'Employee', 'SAU', 'MALE', \
                 DATE '2020-01-01', id FROM legal_entities LIMIT 1 RETURNING tenant_id, id), \
                 s AS (INSERT INTO eos_settlements (tenant_id, employee_id, termination_type, last_working_day, service_days, \
                 wage_base, award_amount, leave_encashment, loan_deduction, net_amount, calculation) \
                 SELECT tenant_id, id, 'RESIGNATION', DATE '2026-12-31', 2557, 100, 0, 0, 0, 0, '{}' FROM e RETURNING tenant_id, id) \
                 INSERT INTO eos_settlement_sheets (tenant_id, settlement_id, asked_by_membership_id) \
                 SELECT s.tenant_id, s.id, $3 FROM s",
    },
    // T-0290 (0174): what a DRAFT settlement does with a changed attendance day, both of a new employee.
    TenantTable {
        name: "payroll_settlement_differences",
        insert: "WITH e AS (INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
                 family_name_en, nationality, gender, hire_date, legal_entity_id) \
                 SELECT $1, 'fsd_' || left(md5($2::text), 10), 'أ', 'ب', 'Fixture', 'Employee', 'SAU', 'MALE', \
                 DATE '2020-01-01', id FROM legal_entities LIMIT 1 RETURNING tenant_id, id), \
                 s AS (INSERT INTO eos_settlements (tenant_id, employee_id, termination_type, last_working_day, service_days, \
                 wage_base, award_amount, leave_encashment, loan_deduction, net_amount, calculation) \
                 SELECT tenant_id, id, 'RESIGNATION', DATE '2026-12-31', 2557, 100, 0, 0, 0, 0, '{}' FROM e RETURNING tenant_id, id), \
                 d AS (INSERT INTO time_sheet_differences (tenant_id, version_id, employee_id, work_date, cause, day_after) \
                 SELECT e.tenant_id, t.current_version_id, e.id, t.month + 12, 'PUNCH', '{}' FROM e, \
                 (SELECT current_version_id, month FROM time_sheets WHERE current_version_id IS NOT NULL LIMIT 1) t RETURNING id) \
                 INSERT INTO payroll_settlement_differences (tenant_id, settlement_id, difference_id, employee_id, choice, facts_digest, \
                 chosen_by_membership_id) \
                 SELECT s.tenant_id, s.id, d.id, e.id, 'TAKE', repeat('0', 64), $3 FROM e, s, d",
    },
    // T-0290 (0176): a day whose salary a settlement pays, of a new employee.
    TenantTable {
        name: "payroll_settled_days",
        insert: "WITH e AS (INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
                 family_name_en, nationality, gender, hire_date, legal_entity_id) \
                 SELECT $1, 'fsy_' || left(md5($2::text), 10), 'أ', 'ب', 'Fixture', 'Employee', 'SAU', 'MALE', \
                 DATE '2020-01-01', id FROM legal_entities WHERE $3::uuid IS NOT NULL LIMIT 1 RETURNING tenant_id, id), \
                 s AS (INSERT INTO eos_settlements (tenant_id, employee_id, termination_type, last_working_day, service_days, \
                 wage_base, award_amount, leave_encashment, loan_deduction, net_amount, calculation) \
                 SELECT tenant_id, id, 'RESIGNATION', DATE '2026-12-31', 2557, 100, 0, 0, 0, 0, '{}' FROM e \
                 RETURNING tenant_id, id, employee_id) \
                 INSERT INTO payroll_settled_days (tenant_id, settlement_id, employee_id, work_date) \
                 SELECT tenant_id, id, employee_id, DATE '2026-12-31' FROM s",
    },
    // T-0152 S2 (0118): the one payment of a CONFIRMED settlement. The seeded settlement is paid already and a
    // statement cannot confirm another one, so the own-tenant insert meets the one-per-settlement key
    // (`OWN_INSERT_REFUSED` in isolation.rs); with another tenant id the same row is refused by RLS first.
    TenantTable {
        name: "eos_settlement_payments",
        insert: "INSERT INTO eos_settlement_payments (tenant_id, settlement_id, amount, paid_on, method, reference, \
                 recorded_by_membership_id) \
                 SELECT $1, id, net_amount, DATE '2026-12-31', 'BANK_TRANSFER', 'TRX-' || left($2::text, 8), $3 \
                 FROM eos_settlements LIMIT 1",
    },
    // T-0152 (0123): that payment is reversed already, and a payment is reversed once (as above).
    TenantTable {
        name: "eos_settlement_payment_reversals",
        insert: "INSERT INTO eos_settlement_payment_reversals (tenant_id, settlement_id, payment_id, reason, \
                 idempotency_key, reversed_by_membership_id) \
                 SELECT $1, settlement_id, id, 'Synthetic reason ' || left($2::text, 8), gen_random_uuid(), $3 \
                 FROM eos_settlement_payments LIMIT 1",
    },
    // T-0152 (0074): an exit case of its own employee (one open case per employee), and a history row of one.
    TenantTable {
        name: "exit_cases",
        insert: "WITH e AS (INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
                 family_name_en, nationality, gender, hire_date, legal_entity_id) \
                 SELECT $1, 'fe_' || left(md5($2::text), 10), 'أ', 'ب', 'Fixture', 'Employee', 'SAU', 'MALE', \
                 DATE '2020-01-01', id FROM legal_entities LIMIT 1 RETURNING tenant_id, id) \
                 INSERT INTO exit_cases (tenant_id, employee_id, initiated_by, legal_reason, notice_date, last_working_day, \
                 notice_required_days, notice_given_days, created_by_membership_id) \
                 SELECT tenant_id, id, 'EMPLOYER', 'CLOSURE', DATE '2026-12-01', DATE '2026-12-31', 0, 30, $3 FROM e",
    },
    TenantTable {
        name: "exit_case_events",
        insert: "WITH e AS (INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
                 family_name_en, nationality, gender, hire_date, legal_entity_id) \
                 SELECT $1, 'fy_' || left(md5($2::text), 10), 'أ', 'ب', 'Fixture', 'Employee', 'SAU', 'MALE', \
                 DATE '2020-01-01', id FROM legal_entities LIMIT 1 RETURNING tenant_id, id), \
                 c AS (INSERT INTO exit_cases (tenant_id, employee_id, initiated_by, legal_reason, notice_date, \
                 last_working_day, notice_required_days, notice_given_days) \
                 SELECT tenant_id, id, 'NONE', 'RETIREMENT', DATE '2026-12-01', DATE '2026-12-31', 0, 30 FROM e \
                 RETURNING tenant_id, id) \
                 INSERT INTO exit_case_events (tenant_id, case_id, kind, actor_membership_id) \
                 SELECT tenant_id, id, 'CREATED', $3 FROM c",
    },
    // T-0257 (0115): a waiting resignation request of its own employee.
    TenantTable {
        name: "resignation_requests",
        insert: "WITH e AS (INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
                 family_name_en, nationality, gender, hire_date, legal_entity_id) \
                 SELECT $1, 'fr_' || left(md5($2::text), 10), 'أ', 'ب', 'Fixture', 'Employee', 'SAU', 'MALE', \
                 DATE '2020-01-01', id FROM legal_entities LIMIT 1 RETURNING tenant_id, id) \
                 INSERT INTO resignation_requests (tenant_id, employee_id, requested_on, last_working_day, reason_code, \
                 notice_required_days, notice_given_days, notice_shortfall_days, requested_by_membership_id) \
                 SELECT tenant_id, id, DATE '2026-12-01', DATE '2026-12-31', 'PERSONAL', 30, 30, 0, $3 FROM e",
    },
    TenantTable {
        name: "loan_installments",
        insert: "WITH l AS (INSERT INTO loans (tenant_id, employee_id, kind, principal, installment_count, first_month) \
                 SELECT $1, id, 'LOAN', 1000, 1, DATE '2027-01-01' FROM employees LIMIT 1 RETURNING tenant_id, id) \
                 INSERT INTO loan_installments (tenant_id, loan_id, seq, due_month, amount) \
                 SELECT tenant_id, id, 1, DATE '2027-01-01', 1000 FROM l",
    },
    // T-0279 S4: a type of loan of the company.
    TenantTable {
        name: "loan_types",
        insert: "INSERT INTO loan_types (tenant_id, kind, name_ar, name_en) \
                 VALUES ($1, 'LOAN', 'سلفة ' || $2::text, 'Loan ' || $2::text)",
    },
    // T-0280 S4c (0137): what a new legal entity states of the loan policy and of a type of loan.
    TenantTable {
        name: "loan_entity_policies",
        insert: "WITH l AS (INSERT INTO legal_entities (tenant_id, name_ar, name_en) \
                 VALUES ($1, 'منشأة ' || $2::text, 'Entity ' || $2::text) RETURNING tenant_id, id) \
                 INSERT INTO loan_entity_policies (tenant_id, legal_entity_id, max_wage_multiple) \
                 SELECT tenant_id, id, 3 FROM l",
    },
    TenantTable {
        name: "loan_type_entities",
        insert: "WITH l AS (INSERT INTO legal_entities (tenant_id, name_ar, name_en) \
                 VALUES ($1, 'منشأة ' || $2::text, 'Entity ' || $2::text) RETURNING tenant_id, id), \
                 t AS (INSERT INTO loan_types (tenant_id, kind, name_ar, name_en) \
                 VALUES ($1, 'LOAN', 'نوع ' || $2::text, 'Type ' || $2::text) RETURNING id) \
                 INSERT INTO loan_type_entities (tenant_id, loan_type_id, legal_entity_id, stopped) \
                 SELECT l.tenant_id, t.id, l.id, false FROM l, t",
    },
    TenantTable {
        name: "loans",
        insert: "INSERT INTO loans (tenant_id, employee_id, kind, principal, installment_count, first_month, \
                 requested_by_membership_id) SELECT $1, id, 'ADVANCE', 1000, 1, DATE '2027-01-01', $3 FROM employees LIMIT 1",
    },
    // T-0154 loans lifecycle: the parent loan is created in the same statement.
    TenantTable {
        name: "loan_change_requests",
        insert: "WITH l AS (INSERT INTO loans (tenant_id, employee_id, kind, principal, installment_count, first_month) \
                 SELECT $1, id, 'LOAN', 1000, 1, DATE '2027-01-01' FROM employees LIMIT 1 RETURNING tenant_id, id, employee_id) \
                 INSERT INTO loan_change_requests (tenant_id, loan_id, employee_id, kind, requested_by_membership_id) \
                 SELECT tenant_id, id, employee_id, 'POSTPONE', $3 FROM l",
    },
    TenantTable {
        name: "loan_consents",
        insert: "WITH l AS (INSERT INTO loans (tenant_id, employee_id, kind, principal, installment_count, first_month) \
                 SELECT $1, id, 'LOAN', 1000, 1, DATE '2027-01-01' FROM employees LIMIT 1 RETURNING tenant_id, id) \
                 INSERT INTO loan_consents (tenant_id, loan_id, seq, answer, principal, installment, month, together, \
                 monthly_wage, share_bp, limit_bp, loans, answered_by_membership_id) \
                 SELECT tenant_id, id, 1, 'AGREED', 1000, 1000, DATE '2027-01-01', 1000, 5000, 2000, 1000, '[]', $3 FROM l",
    },
    TenantTable {
        name: "loan_disbursement_corrections",
        insert: "WITH l AS (INSERT INTO loans (tenant_id, employee_id, kind, principal, installment_count, first_month) \
                 SELECT $1, id, 'LOAN', 1000, 1, DATE '2027-01-01' FROM employees LIMIT 1 RETURNING tenant_id, id) \
                 INSERT INTO loan_disbursement_corrections (tenant_id, loan_id, seq, paid_on, method, reason, \
                 corrected_by_membership_id) \
                 SELECT tenant_id, id, 1, DATE '2027-01-15', 'CASH', 'Synthetic reason', $3 FROM l",
    },
    TenantTable {
        name: "loan_events",
        insert: "WITH l AS (INSERT INTO loans (tenant_id, employee_id, kind, principal, installment_count, first_month) \
                 SELECT $1, id, 'LOAN', 1000, 1, DATE '2027-01-01' FROM employees LIMIT 1 RETURNING tenant_id, id) \
                 INSERT INTO loan_events (tenant_id, loan_id, kind, actor_membership_id) \
                 SELECT tenant_id, id, 'CHANGE_REQUESTED', $3 FROM l",
    },
    TenantTable {
        name: "loan_skipped_months",
        insert: "WITH l AS (INSERT INTO loans (tenant_id, employee_id, kind, principal, installment_count, first_month) \
                 SELECT $1, id, 'LOAN', 1000, 1, DATE '2027-01-01' FROM employees LIMIT 1 RETURNING tenant_id, id) \
                 INSERT INTO loan_skipped_months (tenant_id, loan_id, month, amount, counted, skipped_by_membership_id) \
                 SELECT tenant_id, id, DATE '2027-01-01', 1000, false, $3 FROM l",
    },
    TenantTable {
        name: "loan_additions",
        insert: "WITH l AS (INSERT INTO loans (tenant_id, employee_id, kind, principal, installment_count, first_month) \
                 SELECT $1, id, 'LOAN', 1000, 1, DATE '2027-01-01' FROM employees LIMIT 1 RETURNING tenant_id, id) \
                 INSERT INTO loan_additions (tenant_id, loan_id, field, body, added_by_membership_id) \
                 SELECT tenant_id, id, 'GUARANTORS', 'Synthetic', $3 FROM l",
    },
    TenantTable {
        name: "loan_payments",
        insert: "WITH l AS (INSERT INTO loans (tenant_id, employee_id, kind, principal, installment_count, first_month) \
                 SELECT $1, id, 'LOAN', 1000, 1, DATE '2027-01-01' FROM employees LIMIT 1 RETURNING tenant_id, id) \
                 INSERT INTO loan_payments (tenant_id, loan_id, amount, paid_on, method, effect, recorded_by_membership_id) \
                 SELECT tenant_id, id, 1000, DATE '2027-01-15', 'CASH', 'FULL', $3 FROM l",
    },
    // T-0111 files: metadata only; a link's file is created in the same statement and its hash is
    // random (unique per attempt).
    TenantTable {
        name: "file_links",
        insert: "WITH f AS (INSERT INTO files (tenant_id, owner_type, owner_id, file_name, content_type, size_bytes, \
                 sha256, uploaded_by_membership_id) VALUES ($1, 'fixture', gen_random_uuid(), 'fixture.pdf', \
                 'application/pdf', 10, sha256('fixture'::bytea), $3) RETURNING tenant_id, id) \
                 INSERT INTO file_links (tenant_id, file_id, membership_id, token_hash, expires_at) \
                 SELECT tenant_id, id, $3, sha256(convert_to(gen_random_uuid()::text, 'UTF8')), \
                 now() + interval '1 minute' FROM f",
    },
    TenantTable {
        name: "files",
        insert: "INSERT INTO files (tenant_id, owner_type, owner_id, file_name, content_type, size_bytes, sha256, \
                 uploaded_by_membership_id) VALUES ($1, 'fixture', gen_random_uuid(), 'fixture.pdf', \
                 'application/pdf', 10, sha256('fixture'::bytea), $3)",
    },
    // T-0123 letters: the seeded template is (SALARY_CERTIFICATE, AR), the fixture another pair
    // (one template per type + language; each attempt is rolled back to a savepoint).
    TenantTable {
        name: "hr_letters",
        insert: "INSERT INTO hr_letters (tenant_id, employee_id, letter_type, language, purpose, \
                 requested_by_membership_id) SELECT $1, id, 'NOC', 'AR', 'fixture', $3 FROM employees LIMIT 1",
    },
    TenantTable {
        name: "letter_templates",
        insert: "INSERT INTO letter_templates (tenant_id, letter_type, language, title, body) \
                 VALUES ($1, 'EXPERIENCE', 'EN', 'Fixture', 'Fixture {{employee.name}}')",
    },
    // T-0176 S1 letter kinds and versions: codes derive from the user id (unique per runtime
    // role); a version's kind is created in the same statement.
    TenantTable {
        name: "letter_kinds",
        insert: "INSERT INTO letter_kinds (tenant_id, code, origin, name_ar, name_en) \
                 VALUES ($1, 'co_' || left(md5($2::text), 12), 'COMPANY', 'نوع', 'Fixture kind')",
    },
    TenantTable {
        name: "letter_template_versions",
        insert: "WITH k AS (INSERT INTO letter_kinds (tenant_id, code, origin, name_ar, name_en) \
                 VALUES ($1, 'co_v' || left(md5($2::text), 12), 'COMPANY', 'نوع', 'Fixture kind') \
                 RETURNING tenant_id, code) \
                 INSERT INTO letter_template_versions (tenant_id, kind_code, language, version_no, title, body) \
                 SELECT tenant_id, code, 'EN', 1, 'Fixture', 'Fixture {{employee.name}}' FROM k",
    },
    // T-0176 S2 letter numbering: one series per legal entity and one prefix per company, so each
    // insert makes its own legal entity and derives the prefix from the user id (unique per
    // runtime role); a counter's series is created in the same statement.
    TenantTable {
        name: "letter_number_series",
        insert: "WITH l AS (INSERT INTO legal_entities (tenant_id, name_ar, name_en) \
                 VALUES ($1, 'منشأة', 'Fixture series entity') RETURNING tenant_id, id) \
                 INSERT INTO letter_number_series (tenant_id, legal_entity_id, prefix, year_basis, padding) \
                 SELECT tenant_id, id, upper(left(md5($2::text), 12)), 'GREGORIAN', 3 FROM l",
    },
    TenantTable {
        name: "letter_number_counters",
        insert: "WITH l AS (INSERT INTO legal_entities (tenant_id, name_ar, name_en) \
                 VALUES ($1, 'منشأة', 'Fixture counter entity') RETURNING tenant_id, id), \
                 s AS (INSERT INTO letter_number_series (tenant_id, legal_entity_id, prefix, year_basis, padding) \
                 SELECT tenant_id, id, upper(left(md5('c' || $2::text), 12)), 'NONE', 3 FROM l \
                 RETURNING tenant_id, id) \
                 INSERT INTO letter_number_counters (tenant_id, series_id, year, next_value) \
                 SELECT tenant_id, id, 0, 1 FROM s",
    },
    // T-0124 custody + discipline: codes derive from the user id (unique per runtime role); an
    // assignment's asset is created in the same statement (one OPEN assignment per asset).
    TenantTable {
        name: "custody_assets",
        insert: "INSERT INTO custody_assets (tenant_id, asset_code, category, name) \
                 VALUES ($1, 'FX-' || left(md5($2::text), 12), 'LAPTOP', 'Fixture laptop')",
    },
    TenantTable {
        name: "custody_assignments",
        insert: "WITH a AS (INSERT INTO custody_assets (tenant_id, asset_code, category, name) \
                 VALUES ($1, 'FXA-' || left(md5($2::text), 12), 'PHONE', 'Fixture phone') RETURNING tenant_id, id) \
                 INSERT INTO custody_assignments (tenant_id, asset_id, employee_id, assigned_on, condition_out) \
                 SELECT a.tenant_id, a.id, e.id, DATE '2026-02-01', 'GOOD' FROM a, employees e LIMIT 1",
    },
    // T-0154 B2 custody lifecycle (a request's type is created in the same statement).
    TenantTable {
        name: "custody_requests",
        insert: "WITH t AS (INSERT INTO custody_types (tenant_id, category, name_ar, name_en) \
                 VALUES ($1, 'KEY', 'fxr ' || left(md5($2::text), 12), 'Fixture') RETURNING tenant_id, id) \
                 INSERT INTO custody_requests (tenant_id, employee_id, kind, type_id, wanted_on, requested_by_membership_id) \
                 SELECT t.tenant_id, e.id, 'ISSUE', t.id, DATE '2027-01-01', $3 FROM t, employees e LIMIT 1",
    },
    TenantTable {
        name: "custody_damage_cases",
        insert: "WITH a AS (INSERT INTO custody_assets (tenant_id, asset_code, category, name) \
                 VALUES ($1, 'fxd_' || left(md5($2::text), 12), 'KEY', 'Fixture') RETURNING tenant_id, id), \
                 s AS (INSERT INTO custody_assignments (tenant_id, asset_id, employee_id, assigned_on, condition_out) \
                 SELECT a.tenant_id, a.id, e.id, DATE '2026-02-01', 'GOOD' FROM a, employees e LIMIT 1 \
                 RETURNING tenant_id, id, employee_id) \
                 INSERT INTO custody_damage_cases (tenant_id, assignment_id, employee_id, cause, description, estimated_cost, \
                 opened_by_membership_id) SELECT tenant_id, id, employee_id, 'DAMAGED', 'Fixture damage', 1000, $3 FROM s",
    },
    TenantTable {
        name: "custody_types",
        insert: "INSERT INTO custody_types (tenant_id, category, name_ar, name_en) \
                 VALUES ($1, 'TOOL', 'fx ' || left(md5($2::text), 12), 'Fixture')",
    },
    TenantTable {
        name: "custody_undertakings",
        insert: "INSERT INTO custody_undertakings (tenant_id, version, text_ar, text_en, created_by_membership_id) \
                 VALUES ($1, 2, 'Fixture undertaking', 'Fixture undertaking', $3)",
    },
    TenantTable {
        name: "discipline_violation_types",
        insert: "INSERT INTO discipline_violation_types (tenant_id, code, category, name_ar, name_en, penalties) \
                 VALUES ($1, 'fx_' || left(md5($2::text), 12), 'WORK_HOURS', 'مخالفة', 'Fixture', \
                 '[{}, {}, {}, {}]')",
    },
    TenantTable {
        name: "discipline_violations",
        insert: "INSERT INTO discipline_violations (tenant_id, employee_id, violation_code, occurred_on, discovered_on, \
                 prior_count, occurrence, penalty_kind, daily_wage, deduction_amount, investigation_notes) \
                 SELECT $1, id, 'fx_' || left(md5($2::text), 12), DATE '2026-03-01', DATE '2026-03-01', 0, 1, \
                 'WRITTEN_WARNING', 0, 0, 'Fixture' FROM employees LIMIT 1",
    },
    // T-0142: the employee's statement and his objection, each on a violation created in the same
    // statement (one per runtime role: the code derives from the user id).
    TenantTable {
        name: "discipline_violation_responses",
        insert: "WITH v AS (INSERT INTO discipline_violations (tenant_id, employee_id, violation_code, occurred_on, \
                 discovered_on, prior_count, occurrence, penalty_kind, daily_wage, deduction_amount, investigation_notes) \
                 SELECT $1, id, 'fr_' || left(md5($2::text), 12), DATE '2026-03-01', DATE '2026-03-01', 0, 1, \
                 'WRITTEN_WARNING', 0, 0, 'Fixture' FROM employees LIMIT 1 RETURNING tenant_id, id, employee_id) \
                 INSERT INTO discipline_violation_responses (tenant_id, violation_id, employee_id, statement, statement_at) \
                 SELECT tenant_id, id, employee_id, 'Fixture statement', now() FROM v",
    },
    TenantTable {
        name: "discipline_objections",
        insert: "WITH v AS (INSERT INTO discipline_violations (tenant_id, employee_id, violation_code, occurred_on, \
                 discovered_on, prior_count, occurrence, penalty_kind, daily_wage, deduction_amount, investigation_notes) \
                 SELECT $1, id, 'fo_' || left(md5($2::text), 12), DATE '2026-03-01', DATE '2026-03-01', 0, 1, \
                 'WRITTEN_WARNING', 0, 0, 'Fixture' FROM employees LIMIT 1 RETURNING tenant_id, id, employee_id) \
                 INSERT INTO discipline_objections (tenant_id, violation_id, employee_id, filed_by_membership_id, text, \
                 objection_deadline, answer_due_on) \
                 SELECT tenant_id, id, employee_id, $3, 'Fixture objection', DATE '2026-12-31', DATE '2027-01-15' FROM v",
    },
    // T-0299: the numbers of the module, the exemption from a penalty and what a manager reported.
    TenantTable {
        name: "discipline_counters",
        insert: "INSERT INTO discipline_counters AS c (tenant_id, kind, last_number) VALUES ($1, 'REPORT', 1) \
                 ON CONFLICT (tenant_id, kind) DO UPDATE SET last_number = c.last_number + 1",
    },
    TenantTable {
        name: "discipline_categories",
        insert: "INSERT INTO discipline_categories (tenant_id, code, name_ar, name_en) \
                 VALUES ($1, 'FX_' || upper(left(md5($2::text), 12)), 'فئة', 'Fixture')",
    },
    // T-0327: how serious a violation can be.
    TenantTable {
        name: "discipline_severities",
        insert: "INSERT INTO discipline_severities (tenant_id, code, name_ar, name_en, position) \
                 VALUES ($1, 'FX_' || upper(left(md5($2::text), 12)), 'درجة', 'Fixture', 10)",
    },
    TenantTable {
        name: "discipline_exemptions",
        insert: "WITH v AS (INSERT INTO discipline_violations (tenant_id, employee_id, violation_code, occurred_on, \
                 discovered_on, prior_count, occurrence, penalty_kind, daily_wage, deduction_amount, investigation_notes) \
                 SELECT $1, id, 'fe_' || left(md5($2::text), 12), DATE '2026-03-01', DATE '2026-03-01', 0, 1, \
                 'WRITTEN_WARNING', 0, 0, 'Fixture' FROM employees LIMIT 1 RETURNING tenant_id, id, employee_id) \
                 INSERT INTO discipline_exemptions (tenant_id, violation_id, employee_id, reason, \
                 exempted_by_membership_id, given_up_amount, taken_amount) \
                 SELECT tenant_id, id, employee_id, 'Fixture exemption', $3, 0, 0 FROM v",
    },
    TenantTable {
        name: "discipline_reports",
        insert: "INSERT INTO discipline_reports (tenant_id, employee_id, violation_code, occurred_on, reported_on, \
                 description, reported_by_membership_id) \
                 SELECT $1, id, 'fp_' || left(md5($2::text), 12), DATE '2026-03-01', DATE '2026-03-01', 'Fixture', $3 \
                 FROM employees LIMIT 1",
    },
    // T-0148 tasks: task numbers / counter years derive from the user id (one per runtime role); a
    // child's task is created in the same statement.
    TenantTable {
        name: "task_checklist_items",
        insert: "WITH t AS (INSERT INTO tasks (tenant_id, number, title, source, creator_membership_id, \
                 assignee_membership_id, proof_mode) \
                 VALUES ($1, 'TSK-2001-' || lpad((('x' || left(md5($2::text), 5))::bit(20)::int % 1000000)::text, 6, '0'), \
                 'Fixture', 'MANUAL', $3, $3, 'SELF') RETURNING tenant_id, id) \
                 INSERT INTO task_checklist_items (tenant_id, task_id, position, text) SELECT tenant_id, id, 0, 'Fixture' FROM t",
    },
    TenantTable {
        name: "task_comments",
        insert: "WITH t AS (INSERT INTO tasks (tenant_id, number, title, source, creator_membership_id, \
                 assignee_membership_id, proof_mode) \
                 VALUES ($1, 'TSK-2002-' || lpad((('x' || left(md5($2::text), 5))::bit(20)::int % 1000000)::text, 6, '0'), \
                 'Fixture', 'MANUAL', $3, $3, 'SELF') RETURNING tenant_id, id) \
                 INSERT INTO task_comments (tenant_id, task_id, author_membership_id, body) \
                 SELECT tenant_id, id, $3, 'Fixture' FROM t",
    },
    TenantTable {
        name: "task_counters",
        insert: "INSERT INTO task_counters (tenant_id, year, last_value) \
                 VALUES ($1, 2000 + (('x' || left(md5($2::text), 3))::bit(12)::int % 7999), 1)",
    },
    TenantTable {
        name: "task_events",
        insert: "WITH t AS (INSERT INTO tasks (tenant_id, number, title, source, creator_membership_id, \
                 assignee_membership_id, proof_mode) \
                 VALUES ($1, 'TSK-2003-' || lpad((('x' || left(md5($2::text), 5))::bit(20)::int % 1000000)::text, 6, '0'), \
                 'Fixture', 'MANUAL', $3, $3, 'SELF') RETURNING tenant_id, id) \
                 INSERT INTO task_events (tenant_id, task_id, kind, actor_membership_id) SELECT tenant_id, id, 'CREATED', $3 FROM t",
    },
    // T-0199: a run of a rule created in the same statement, and a step of such a run.
    TenantTable {
        name: "task_rule_runs",
        insert: "WITH r AS (INSERT INTO task_rules (tenant_id, event_code, name_ar, name_en, lines, enabled) \
                 VALUES ($1, 'REQUEST_APPROVED', 'قاعدة', 'Fixture', '[{\"title\": \"Fixture\"}]', false) \
                 RETURNING tenant_id, id) \
                 INSERT INTO task_rule_runs (tenant_id, rule_id, event_code, source_ref, outcome, plan) \
                 SELECT tenant_id, id, 'REQUEST_APPROVED', gen_random_uuid(), 'MATCHED', '{\"lines\": []}' FROM r",
    },
    TenantTable {
        name: "task_rule_steps",
        insert: "WITH r AS (INSERT INTO task_rules (tenant_id, event_code, name_ar, name_en, lines, enabled) \
                 VALUES ($1, 'REQUEST_APPROVED', 'قاعدة', 'Fixture', '[{\"title\": \"Fixture\"}]', false) \
                 RETURNING tenant_id, id), \
                 u AS (INSERT INTO task_rule_runs (tenant_id, rule_id, event_code, source_ref, outcome, plan) \
                 SELECT tenant_id, id, 'REQUEST_APPROVED', gen_random_uuid(), 'MATCHED', '{\"lines\": []}' FROM r \
                 RETURNING tenant_id, id) \
                 INSERT INTO task_rule_steps (tenant_id, run_id, line, outcome) \
                 SELECT tenant_id, id, 0, 'CONDITION_FALSE' FROM u",
    },
    // T-0258 S1 (0113): an exit plan and the rule that holds its lines, in the same statement.
    TenantTable {
        name: "exit_plans",
        insert: "WITH r AS (INSERT INTO task_rules (tenant_id, event_code, name_ar, name_en, lines, enabled) \
                 VALUES ($1, 'EOS_CASE_OPENED', 'خطة', 'Fixture', '[{\"title\": \"Fixture\"}]', false) \
                 RETURNING tenant_id, id) \
                 INSERT INTO exit_plans (tenant_id, rule_id) SELECT tenant_id, id FROM r",
    },
    // T-0209 (0179): a task of the company, and the same as a task of an approval path.
    TenantTable {
        name: "company_tasks",
        insert: "INSERT INTO company_tasks (tenant_id, module, name_ar, name_en, due_days, assignee_kind, \
                 assignee_membership_id) VALUES ($1, 'GENERAL', 'مهمة', 'Fixture', 3, 'PERSON', $3)",
    },
    TenantTable {
        name: "approval_chain_tasks",
        insert: "WITH r AS (INSERT INTO task_rules (tenant_id, event_code, name_ar, name_en, lines, enabled) \
                 VALUES ($1, 'REQUEST_APPROVED', 'قاعدة', 'Fixture', '[{\"title\": \"Fixture\"}]', false) \
                 RETURNING tenant_id, id), \
                 c AS (INSERT INTO company_tasks (tenant_id, module, name_ar, name_en, due_days, assignee_kind, \
                 assignee_membership_id) VALUES ($1, 'GENERAL', 'مهمة', 'Fixture', 3, 'PERSON', $3) RETURNING id) \
                 INSERT INTO approval_chain_tasks (tenant_id, rule_id, company_task_id, position) \
                 SELECT r.tenant_id, r.id, c.id, 0 FROM r, c",
    },
    TenantTable {
        name: "task_rules",
        insert: "INSERT INTO task_rules (tenant_id, event_code, name_ar, name_en, lines, enabled) \
                 VALUES ($1, 'REQUEST_APPROVED', 'قاعدة', 'Fixture', '[{\"title\": \"Fixture\"}]', false)",
    },
    TenantTable {
        name: "task_series",
        insert: "INSERT INTO task_series (tenant_id, creator_membership_id, frequency, next_due_on, lead_days) \
                 VALUES ($1, $3, 'DAILY', DATE '2026-12-31', 3)",
    },
    TenantTable {
        name: "task_templates",
        insert: "INSERT INTO task_templates (tenant_id, name_ar, name_en, title_pattern) \
                 VALUES ($1, 'قالب', 'Fixture', 'Fixture')",
    },
    TenantTable {
        name: "tasks",
        insert: "INSERT INTO tasks (tenant_id, number, title, source, creator_membership_id, assignee_membership_id, \
                 proof_mode) \
                 VALUES ($1, 'TSK-2004-' || lpad((('x' || left(md5($2::text), 5))::bit(20)::int % 1000000)::text, 6, '0'), \
                 'Fixture', 'MANUAL', $3, $3, 'SELF')",
    },
    // T-0149 attendance month: the open sheet (and version) are created in the same statement. A difference needs a
    // confirmed version, so it points at the seeded one, on a day without a seeded difference.
    TenantTable {
        name: "time_sheet_days",
        insert: concat!(
            sheet_version_cte!(),
            " INSERT INTO time_sheet_days (tenant_id, version_id, employee_id, work_date, status) \
             SELECT v.tenant_id, v.id, e.id, v.closed_through, 'PRESENT' FROM v, employees e LIMIT 1"
        ),
    },
    TenantTable {
        name: "time_sheet_decisions",
        insert: concat!(
            sheet_cte!(),
            " INSERT INTO time_sheet_decisions (tenant_id, sheet_id, employee_id, work_date, item, decision, facts, \
             decided_by_membership_id) \
             SELECT s.tenant_id, s.id, e.id, s.month, 'ABSENCE', 'CONFIRMED', '{}', $3 FROM s, employees e LIMIT 1"
        ),
    },
    TenantTable {
        name: "time_sheet_differences",
        insert: "INSERT INTO time_sheet_differences (tenant_id, version_id, employee_id, work_date, cause, day_after) \
                 SELECT $1, s.current_version_id, e.id, s.month + 11, 'PUNCH', '{}' FROM time_sheets s, employees e \
                 WHERE s.current_version_id IS NOT NULL LIMIT 1",
    },
    TenantTable {
        name: "time_sheet_events",
        insert: concat!(
            sheet_cte!(),
            " INSERT INTO time_sheet_events (tenant_id, sheet_id, kind, actor_membership_id) \
             SELECT tenant_id, id, 'TEAM_REVIEWED', $3 FROM s"
        ),
    },
    TenantTable {
        name: "time_sheet_exclusions",
        insert: concat!(
            sheet_cte!(),
            " INSERT INTO time_sheet_exclusions (tenant_id, sheet_id, employee_id, reason, excluded_by_membership_id) \
             SELECT s.tenant_id, s.id, e.id, 'Fixture', $3 FROM s, employees e LIMIT 1"
        ),
    },
    TenantTable {
        name: "time_sheet_opinions",
        insert: concat!(
            sheet_cte!(),
            " INSERT INTO time_sheet_opinions (tenant_id, sheet_id, employee_id, work_date, item, opinion, \
             given_by_membership_id) \
             SELECT s.tenant_id, s.id, e.id, s.month, 'ABSENCE', 'DID_NOT_ATTEND', $3 FROM s, employees e LIMIT 1"
        ),
    },
    // T-0256 S1: a day of a new open sheet marked ready for payroll.
    TenantTable {
        name: "time_sheet_ready_days",
        insert: concat!(
            sheet_cte!(),
            " INSERT INTO time_sheet_ready_days (tenant_id, sheet_id, work_date, marked_by_membership_id) \
             SELECT tenant_id, id, month, $3 FROM s"
        ),
    },
    // T-0288 S2: the days of a person on a version that is not confirmed yet.
    TenantTable {
        name: "time_sheet_people",
        insert: concat!(
            sheet_version_cte!(),
            " INSERT INTO time_sheet_people (tenant_id, version_id, employee_id, first_day, last_day) \
             SELECT v.tenant_id, v.id, e.id, v.closed_through, v.closed_through FROM v, employees e LIMIT 1"
        ),
    },
    // T-0288 S2d: somebody paid before the version in force was confirmed (a fresh employee: one row per person and version).
    TenantTable {
        name: "time_sheet_unpaid_people",
        insert: "WITH e AS (INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
                 family_name_en, nationality, gender, hire_date, legal_entity_id) \
                 SELECT $1, 'FU' || left(md5(random()::text), 20), 'أ', 'ب', 'A', 'B', 'SAU', 'MALE', DATE '2026-01-01', id \
                 FROM legal_entities LIMIT 1 RETURNING tenant_id, id) \
                 INSERT INTO time_sheet_unpaid_people (tenant_id, version_id, employee_id) \
                 SELECT e.tenant_id, s.current_version_id, e.id FROM time_sheets s, e \
                 WHERE s.current_version_id IS NOT NULL LIMIT 1",
    },
    TenantTable {
        name: "time_sheet_versions",
        insert: concat!(
            sheet_cte!(),
            " INSERT INTO time_sheet_versions (tenant_id, sheet_id, version_no, closed_through, policy, \
             confirmed_by_membership_id) SELECT tenant_id, id, 1, month + 27, '{}', $3 FROM s"
        ),
    },
    TenantTable {
        name: "time_sheets",
        insert: "INSERT INTO time_sheets (tenant_id, legal_entity_id, month) \
                 SELECT $1, id, DATE '2030-01-01' FROM legal_entities LIMIT 1",
    },
    // T-0119 today tables: the subject derives from the user id (one alert per runtime role); the
    // receipt's alert is created in the same statement.
    TenantTable {
        name: "today_alert_receipts",
        insert: "WITH a AS (INSERT INTO today_alerts (tenant_id, kind, threshold_days, subject_id, due_date) \
                 VALUES ($1, 'APPROVAL_OVERDUE', 0, gen_random_uuid(), DATE '2026-12-01') RETURNING id) \
                 INSERT INTO today_alert_receipts (tenant_id, alert_id, membership_id, read_at) \
                 SELECT $1, a.id, $3, now() FROM a",
    },
    TenantTable {
        name: "today_alerts",
        insert: "INSERT INTO today_alerts (tenant_id, kind, threshold_days, subject_id, due_date) \
                 VALUES ($1, 'APPROVAL_OVERDUE', 0, $2, DATE '2026-12-01')",
    },
    // E-mail and token derive from the user id: one open invite per (tenant, e-mail) (T-0091).
    TenantTable {
        name: "user_invites",
        insert: "INSERT INTO user_invites (tenant_id, email, role_codes, token_hash, expires_at, invited_by_membership_id) \
                 VALUES ($1, 'invitee-' || $2::text || '@example.test', ARRAY['owner'], \
                         sha256(convert_to($2::text, 'UTF8')), clock_timestamp() + interval '1 hour', $3)",
    },
    TenantTable {
        name: "user_memberships",
        insert: "INSERT INTO user_memberships (tenant_id, user_id) VALUES ($1, $2)",
    },
    TenantTable {
        name: "work_locations",
        insert: "INSERT INTO work_locations (tenant_id, name_ar, name_en) VALUES ($1, 'موقع', 'fixture')",
    },
];

/// Synthetic permission codes the fixtures use (global catalog, written by the owner).
pub const FIXTURE_PERMISSIONS: [&str; 2] = ["platform.fixture.read", "platform.fixture.write"];

/// One tenant with one active user membership.
#[derive(Debug, Clone, Copy)]
pub struct Tenant {
    pub id: Uuid,
    pub user_id: Uuid,
    pub membership_id: Uuid,
}

impl Tenant {
    pub fn context(&self) -> TenantContext {
        TenantContext {
            tenant_id: TenantId::from_uuid(self.id),
        }
    }
}

/// Owner transaction bound to `tenant` (fixtures only).
pub async fn owner_tx(pool: &PgPool, tenant: Uuid) -> Transaction<'static, Postgres> {
    let mut tx = pool.begin().await.expect("begin");
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(tenant.to_string())
        .execute(&mut *tx)
        .await
        .expect("set tenant");
    tx
}

pub async fn insert_tenant(pool: &PgPool, label: &str) -> Uuid {
    let id = Uuid::now_v7();
    sqlx::query("INSERT INTO tenants (id, name_ar, name_en) VALUES ($1, $2, $3)")
        .bind(id)
        .bind(format!("شركة {label}"))
        .bind(format!("Company {label}"))
        .execute(pool)
        .await
        .expect("insert tenant");
    id
}

pub async fn insert_user(pool: &PgPool, email: &str) -> Uuid {
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO users (id, email, password_hash) VALUES ($1, $2, 'argon2-synthetic-hash')",
    )
    .bind(id)
    .bind(email)
    .execute(pool)
    .await
    .expect("insert user");
    id
}

pub async fn insert_membership(pool: &PgPool, tenant: Uuid, user: Uuid, roles: &[&str]) -> Uuid {
    let id = Uuid::now_v7();
    let mut tx = owner_tx(pool, tenant).await;
    sqlx::query("INSERT INTO user_memberships (id, tenant_id, user_id) VALUES ($1, $2, $3)")
        .bind(id)
        .bind(tenant)
        .bind(user)
        .execute(&mut *tx)
        .await
        .expect("insert membership");
    for role in roles {
        // role_code is a composite FK to roles (0009): the role row must exist first.
        sqlx::query(
            "INSERT INTO roles (tenant_id, code, name_ar, name_en) VALUES ($1, $2, 'دور تجريبي', 'Synthetic role')
             ON CONFLICT (tenant_id, code) DO NOTHING",
        )
        .bind(tenant)
        .bind(*role)
        .execute(&mut *tx)
        .await
        .expect("insert role");
        sqlx::query(
            "INSERT INTO membership_roles (id, tenant_id, membership_id, role_code) VALUES ($1, $2, $3, $4)",
        )
        .bind(Uuid::now_v7())
        .bind(tenant)
        .bind(id)
        .bind(*role)
        .execute(&mut *tx)
        .await
        .expect("insert membership role");
    }
    tx.commit().await.expect("commit");
    id
}

pub async fn insert_note(pool: &PgPool, tenant: Uuid, author: Uuid, body: &str) -> Uuid {
    let id = Uuid::now_v7();
    let mut tx = owner_tx(pool, tenant).await;
    sqlx::query(
        "INSERT INTO demo_notes (id, tenant_id, author_membership_id, body) VALUES ($1, $2, $3, $4)",
    )
    .bind(id)
    .bind(tenant)
    .bind(author)
    .bind(body)
    .execute(&mut *tx)
    .await
    .expect("insert note");
    tx.commit().await.expect("commit");
    id
}

pub async fn insert_job(pool: &PgPool, tenant: Uuid, kind: &str, max_attempts: i32) -> Uuid {
    let id = Uuid::now_v7();
    let mut tx = owner_tx(pool, tenant).await;
    sqlx::query(
        "INSERT INTO jobs (id, tenant_id, kind, payload, max_attempts) VALUES ($1, $2, $3, '{\"step\": 1}', $4)",
    )
    .bind(id)
    .bind(tenant)
    .bind(kind)
    .bind(max_attempts)
    .execute(&mut *tx)
    .await
    .expect("insert job");
    tx.commit().await.expect("commit");
    id
}

/// The global permission codes of `FIXTURE_PERMISSIONS` (idempotent).
pub async fn insert_fixture_permissions(pool: &PgPool) {
    for code in FIXTURE_PERMISSIONS {
        sqlx::query(
            "INSERT INTO permissions (code, module, description) VALUES ($1, 'platform', 'Synthetic test permission')
             ON CONFLICT (code) DO NOTHING",
        )
        .bind(code)
        .execute(pool)
        .await
        .expect("insert permission");
    }
}

/// One row in each Phase 2 schema A table (T-0090) for `tenant`: a legal entity, a setting, a
/// flag, the `owner` role with one permission, and one audit event by `membership`.
pub async fn insert_platform_rows(pool: &PgPool, tenant: Uuid, user: Uuid, membership: Uuid) {
    insert_fixture_permissions(pool).await;
    let mut tx = owner_tx(pool, tenant).await;
    for statement in [
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en, unified_number) VALUES ($1, 'منشأة تجريبية', 'Synthetic establishment', '7000000001')",
        "INSERT INTO tenant_settings (tenant_id, key, value_type, value) VALUES ($1, 'locale.default_language', 'string', '\"ar\"')",
        "INSERT INTO feature_flags (tenant_id, key, enabled, source) VALUES ($1, 'seed.flag', false, 'PLAN')",
        "INSERT INTO roles (tenant_id, code, name_ar, name_en, is_system) VALUES ($1, 'owner', 'المالك', 'Owner', true) \
         ON CONFLICT (tenant_id, code) DO UPDATE SET is_system = true",
        "INSERT INTO role_permissions (tenant_id, role_id, permission_code) \
         SELECT $1, id, 'platform.fixture.read' FROM roles WHERE code = 'owner'",
        "INSERT INTO audit_events (tenant_id, actor_kind, actor_user_id, actor_membership_id, action, entity_type, after_data) \
         VALUES ($1, 'USER', $2, $3, 'platform.seed.create', 'seed', '{\"step\": 1}')",
        "INSERT INTO tenant_keks (tenant_id, kek_ref) VALUES ($1, 'seed-kek')",
        "INSERT INTO tenant_data_keys (tenant_id, purpose, version, status, kek_id, wrapped_key) \
         VALUES ($1, 'blind_index', 1, 'active', 'seed-kek', sha512(convert_to('seed-' || $1::text, 'UTF8')))",
        "INSERT INTO tenant_secrets (tenant_id, name, version, status, ciphertext) \
         VALUES ($1, 'seed.secret', 1, 'active', sha512(convert_to('seed-secret-' || $1::text, 'UTF8')))",
        "INSERT INTO user_invites (tenant_id, email, role_codes, token_hash, expires_at, invited_by_membership_id) \
         VALUES ($1, 'seed-invitee-' || $1::text || '@example.test', ARRAY['owner'], \
                 sha256(convert_to('seed-invite-' || $1::text || $2::text, 'UTF8')), clock_timestamp() + interval '1 hour', $3)",
        // T-0110 job runtime tables.
        "INSERT INTO job_schedules (tenant_id, name, kind, cron) VALUES ($1, 'seed.nightly', 'demo.echo', '0 2 * * *')",
        "INSERT INTO outbox_events (tenant_id, event_type, payload) VALUES ($1, 'seed.thing.created', '{\"step\": 1}')",
        // The ledger row points at the tenant's one seeded job (run-once), so every table keeps
        // exactly one seeded row.
        "INSERT INTO job_external_actions (tenant_id, action_request_id, attempt, job_id) \
         SELECT tenant_id, gen_random_uuid(), 1, id FROM jobs WHERE tenant_id = $1",
        // T-0244 S4: a queued operation on that job.
        "INSERT INTO async_operations (tenant_id, kind, idempotency_key, subject_id, requested_by_membership_id, job_id) \
         SELECT tenant_id, kind, gen_random_uuid(), id, $3, id FROM jobs WHERE tenant_id = $1",
        // T-0113 approvals: one type, and one chain / request / history row / delegation on it.
        "INSERT INTO approval_request_types (tenant_id, code, name_ar, name_en) VALUES ($1, 'seed.leave', 'إجازة', 'Leave')",
        "INSERT INTO approval_chains (tenant_id, request_type_id, name, priority, steps) \
         SELECT $1, id, 'Seed chain', 0, '[{\"actor\": \"ROLE\", \"role_code\": \"owner\", \"sla_days\": 0, \"on_timeout\": \"ESCALATE\"}]' \
         FROM approval_request_types WHERE tenant_id = $1",
        "INSERT INTO approval_requests (tenant_id, request_type_id, requester_membership_id, subject_ref, chain_id, \
         chain_version, steps, current_step, assignee_role_code) \
         SELECT $1, t.id, $3, $3, c.id, 1, c.steps, 1, 'owner' FROM approval_request_types t \
         JOIN approval_chains c ON c.tenant_id = t.tenant_id AND c.request_type_id = t.id WHERE t.tenant_id = $1",
        "INSERT INTO approval_history (tenant_id, request_id, round, step, event, actor_membership_id) \
         SELECT $1, id, 1, 1, 'SUBMIT', $3 FROM approval_requests WHERE tenant_id = $1",
        "INSERT INTO approval_delegations (tenant_id, from_membership_id, to_membership_id, starts_on, ends_on, \
         created_by_membership_id) VALUES ($1, $3, $3, '2026-12-01', '2026-12-31', $3)",
        // T-0147: the seed type's first (draft) form version.
        "INSERT INTO approval_form_versions (tenant_id, request_type_id, version, created_by_membership_id) \
         SELECT $1, id, 1, $3 FROM approval_request_types WHERE tenant_id = $1",
        // T-0117 people tables (synthetic, no identity numbers).
        "INSERT INTO org_units (tenant_id, name_ar, name_en) VALUES ($1, 'وحدة تجريبية', 'Synthetic unit')",
        "INSERT INTO positions (tenant_id, title_ar, title_en) VALUES ($1, 'وظيفة تجريبية', 'Synthetic position')",
        "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, family_name_en, \
           nationality, gender, hire_date, legal_entity_id, org_unit_id, position_id) \
         SELECT $1, 'SEED-1', 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'FEMALE', DATE '2026-01-01', l.id, \
           (SELECT id FROM org_units WHERE tenant_id = $1), (SELECT id FROM positions WHERE tenant_id = $1) \
         FROM legal_entities l WHERE l.tenant_id = $1",
        "INSERT INTO identity_documents (tenant_id, employee_id, document_type, expiry_date) \
         SELECT $1, id, 'NATIONAL_ID', DATE '2030-01-01' FROM employees WHERE tenant_id = $1",
        "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, weekly_hours, basic_salary) \
         SELECT $1, id, 'INDEFINITE', DATE '2026-01-01', 48, 500000 FROM employees WHERE tenant_id = $1",
        "INSERT INTO employment_events (tenant_id, employee_id, event_type, effective_date) \
         SELECT $1, id, 'HIRE', DATE '2026-01-01' FROM employees WHERE tenant_id = $1",
        // T-0211 S1: a decided probation end of the seed contract (its history line), and the opinion heard.
        "INSERT INTO contract_reviews (tenant_id, employee_id, contract_id, subject, stage, due_date, opinion, opinion_at, \
         opinion_by_membership_id, decision, reason, decided_on, decided_by_membership_id, decided_at, history_event_id) \
         SELECT $1, c.employee_id, c.id, 'PROBATION_END', 0, DATE '2026-03-31', 'CONFIRM', now(), $3, 'CONFIRM', \
         'Synthetic reason', DATE '2026-03-30', $3, now(), \
         (SELECT id FROM employment_events WHERE tenant_id = $1 ORDER BY id LIMIT 1) \
         FROM contracts c WHERE c.tenant_id = $1",
        // T-0278 S0: the seed contract pays more from a date.
        "INSERT INTO contract_pay_changes (tenant_id, contract_id, change_no, effective_from, basic_salary, \
         housing_allowance, other_allowances, reason, history_event_id, created_by_membership_id) \
         SELECT $1, c.id, 1, DATE '2026-06-01', 550000, 0, 0, 'Synthetic', \
         (SELECT id FROM employment_events WHERE tenant_id = $1 ORDER BY id LIMIT 1), $3 \
         FROM contracts c WHERE c.tenant_id = $1",
        // T-0249 S1: a business unit managed by the seed employee, and a grade.
        "INSERT INTO business_units (tenant_id, code, name_ar, name_en, manager_employee_id) \
         SELECT $1, 'SEED', 'وحدة عمل تجريبية', 'Seed business unit', id FROM employees WHERE tenant_id = $1",
        "INSERT INTO grades (tenant_id, code, name_ar, name_en, sort_order) VALUES ($1, 'SEED', 'درجة', 'Seed grade', 1)",
        // T-0200 employee file: one row per table, nothing encrypted.
        "INSERT INTO work_locations (tenant_id, name_ar, name_en) VALUES ($1, 'موقع تجريبي', 'Synthetic location')",
        // T-0249 S2: an area managed by the seed employee, the location under it in its own time zone.
        "INSERT INTO areas (tenant_id, code, name_ar, name_en, country, manager_employee_id) \
         SELECT $1, 'SEED', 'منطقة تجريبية', 'Seed area', 'SAU', id FROM employees WHERE tenant_id = $1",
        "UPDATE work_locations SET area_id = (SELECT id FROM areas WHERE tenant_id = $1), time_zone = 'Asia/Riyadh' \
         WHERE tenant_id = $1",
        "INSERT INTO employee_private_details (tenant_id, employee_id) SELECT $1, id FROM employees WHERE tenant_id = $1",
        "INSERT INTO employee_emergency_contacts (tenant_id, employee_id, call_order, relationship) \
         SELECT $1, id, 1, 'SIBLING' FROM employees WHERE tenant_id = $1",
        "INSERT INTO employee_dependants (tenant_id, employee_id, relationship, purposes) \
         SELECT $1, id, 'SON', '{MEDICAL_INSURANCE}' FROM employees WHERE tenant_id = $1",
        "INSERT INTO employee_qualifications (tenant_id, employee_id, level, subject) \
         SELECT $1, id, 'BACHELOR', 'Synthetic subject' FROM employees WHERE tenant_id = $1",
        // T-0238: one company field and its value (the isolation test wants exactly one row per table).
        "INSERT INTO employee_field_definitions (tenant_id, field_type, category, label_ar, label_en, position, options) \
         VALUES ($1, 'SINGLE_CHOICE', 'JOB', 'مقاس الزي', 'Uniform size', 1, \
         '[{\"id\": \"m\", \"label_ar\": \"وسط\", \"label_en\": \"Medium\"}]'::jsonb)",
        "INSERT INTO employee_field_values (tenant_id, employee_id, field_id, value) \
         SELECT $1, e.id, d.id, '\"m\"'::jsonb \
         FROM employees e JOIN employee_field_definitions d ON d.tenant_id = e.tenant_id WHERE e.tenant_id = $1",
        "INSERT INTO employee_drafts (tenant_id, created_by_membership_id) VALUES ($1, $3)",
        // T-0264 S1: the new-hire form (one field, one paper), the draft's space and its paper.
        "INSERT INTO prehire_form_fields (tenant_id, code, required) VALUES ($1, 'iban', true)",
        "INSERT INTO prehire_paper_types (tenant_id, name_ar, name_en, required, sort_order) \
         VALUES ($1, 'صورة الهوية', 'ID copy', true, 1)",
        "INSERT INTO prehire_spaces (tenant_id, draft_id, sections, field_codes, required_codes, created_by_membership_id) \
         SELECT $1, id, '{BANK,PAPERS}', '{iban}', '{iban}', $3 FROM employee_drafts WHERE tenant_id = $1",
        "INSERT INTO prehire_space_papers (tenant_id, space_id, name_ar, name_en, required, sort_order) \
         SELECT $1, id, 'صورة الهوية', 'ID copy', true, 1 FROM prehire_spaces WHERE tenant_id = $1",
        // T-0239: one saved view of the employee list.
        "INSERT INTO employee_list_views (tenant_id, owner_membership_id, name, columns, filters) \
         VALUES ($1, $3, 'Seed view', '{NAME_AR,HIRE_DATE}', '{\"status\": \"ACTIVE\"}'::jsonb)",
        "INSERT INTO employment_changes (tenant_id, employee_id, effective_date, reason, fields, work_location_id, \
           requested_by_membership_id) \
         SELECT $1, e.id, DATE '2027-01-01', 'Synthetic reason', '{WORK_LOCATION}', l.id, $3 \
         FROM employees e JOIN work_locations l ON l.tenant_id = e.tenant_id WHERE e.tenant_id = $1",
        // T-0118 leave tables: one type, one holiday, one balance and one request.
        "INSERT INTO leave_types (tenant_id, code, effective_from, name_ar, name_en, balance_rule, day_count) \
         VALUES ($1, 'seed', DATE '2026-01-01', 'نوع تجريبي', 'Seed type', 'NONE', 'CALENDAR')",
        "INSERT INTO leave_holidays (tenant_id, holiday_date, code, name_ar, name_en) \
         VALUES ($1, DATE '2026-09-23', 'NATIONAL_DAY', 'اليوم الوطني', 'National Day')",
        "INSERT INTO leave_balances (tenant_id, employee_id, leave_type_code, adjustment_x100) \
         SELECT $1, id, 'seed', 500 FROM employees WHERE tenant_id = $1",
        // T-0252 S1: the default entitlement, held by the seed employee.
        "INSERT INTO leave_entitlements (tenant_id, name_ar, name_en, days_per_year, is_default) \
         VALUES ($1, 'استحقاق تجريبي', 'Seed entitlement', 26, true)",
        "INSERT INTO leave_employee_entitlements (tenant_id, employee_id, entitlement_id, effective_from, days_per_year, \
           source) \
         SELECT $1, e.id, x.id, DATE '2026-01-01', 26, 'ASSIGNED' \
         FROM employees e JOIN leave_entitlements x ON x.tenant_id = e.tenant_id WHERE e.tenant_id = $1",
        // T-0252 S3: the seed employee's own leave year and one written year end.
        "INSERT INTO leave_employee_balance_years (tenant_id, employee_id, balance_year) \
         SELECT $1, id, 'CALENDAR' FROM employees WHERE tenant_id = $1",
        "INSERT INTO leave_year_end_lines (tenant_id, employee_id, leave_type_code, year_end, held_x100, kept_x100, \
           lapsed_x100, rule, cap_days) \
         SELECT $1, id, 'annual', DATE '2026-01-01', 3500, 3000, 500, 'CARRY_UP_TO', 30 FROM employees WHERE tenant_id = $1",
        // T-0116 d669-1: HR's correction of that year end.
        "INSERT INTO leave_year_end_corrections (tenant_id, employee_id, leave_type_code, year_end, lapsed_x100, reason, \
           corrected_by_membership_id) \
         SELECT $1, id, 'annual', DATE '2026-01-01', 0, 'Seed correction', $3 FROM employees WHERE tenant_id = $1",
        "INSERT INTO leave_requests (tenant_id, employee_id, leave_type_id, leave_type_code, start_date, end_date, \
           days, pay_breakdown, requested_by_membership_id) \
         SELECT $1, e.id, t.id, t.code, DATE '2026-03-01', DATE '2026-03-02', 2, '[]', $3 \
         FROM employees e JOIN leave_types t ON t.tenant_id = e.tenant_id WHERE e.tenant_id = $1",
        // T-0153: a change of that leave.
        "INSERT INTO leave_changes (tenant_id, leave_request_id, employee_id, kind, end_date_before, end_date_after, \
           days_change_x100, approval_request_id, requested_by_membership_id) \
         SELECT $1, r.id, r.employee_id, 'EXTEND', r.end_date, r.end_date + 1, 100, a.id, $3 \
         FROM leave_requests r JOIN approval_requests a ON a.tenant_id = r.tenant_id WHERE r.tenant_id = $1 LIMIT 1",
        // T-0120 attendance tables: a shift, its assignment, a punch and a correction.
        "INSERT INTO time_shifts (tenant_id, code, name_ar, name_en, start_time, end_time, work_days, is_default) \
         VALUES ($1, 'SEED', 'وردية تجريبية', 'Seed shift', TIME '08:00', TIME '17:00', '{7,1,2,3,4}', true)",
        "INSERT INTO time_shift_assignments (tenant_id, shift_id, employee_id, effective_from) \
         SELECT $1, s.id, e.id, DATE '2026-01-01' FROM time_shifts s JOIN employees e ON e.tenant_id = s.tenant_id \
         WHERE s.tenant_id = $1",
        "INSERT INTO time_punches (tenant_id, employee_id, punched_at, direction, source, recorded_by_membership_id) \
         SELECT $1, id, TIMESTAMPTZ '2026-03-03 05:00Z', 'IN', 'MANUAL', $3 FROM employees WHERE tenant_id = $1",
        "INSERT INTO time_corrections (tenant_id, employee_id, work_date, check_out_at, reason, requested_by_membership_id) \
         SELECT $1, id, DATE '2026-03-03', TIMESTAMPTZ '2026-03-03 14:00Z', 'Seed', $3 FROM employees WHERE tenant_id = $1",
        "INSERT INTO time_short_absences (tenant_id, employee_id, work_date, starts_at, ends_at, minutes, month_minutes, \
         reason, requested_by_membership_id) \
         SELECT $1, id, DATE '2026-03-03', TIMESTAMPTZ '2026-03-03 05:00Z', TIMESTAMPTZ '2026-03-03 06:00Z', 60, 60, \
         'Seed', $3 FROM employees WHERE tenant_id = $1",
        "INSERT INTO time_overtime_requests (tenant_id, employee_id, work_date, minutes, reason, requested_by_membership_id) \
         SELECT $1, id, DATE '2026-03-03', 60, 'Seed', $3 FROM employees WHERE tenant_id = $1",
        // T-0237: an overtime policy covering the seed employee.
        "INSERT INTO time_policies (tenant_id, kind, name, position, applies_to_all, rules) \
         VALUES ($1, 'OVERTIME', 'Seed', 1, false, '{\"money\": {\"enabled\": true, \"rate\": \"DOUBLE\", \
         \"multiplier_bp\": 20000}}'::jsonb)",
        "INSERT INTO time_policy_targets (tenant_id, policy_id, employee_id) \
         SELECT $1, p.id, e.id FROM time_policies p JOIN employees e ON e.tenant_id = p.tenant_id \
         WHERE p.tenant_id = $1",
        // T-0242: the seed punch kept a position, a location group with the seed location, and the seed employee's own
        // location policy (the seed policy: the database does not check its kind).
        "INSERT INTO time_punch_positions (tenant_id, punch_id, latitude, longitude, purge_after) \
         SELECT $1, id, 24.7136, 46.6753, DATE '2026-09-01' FROM time_punches WHERE tenant_id = $1",
        // T-0255 S1: the seed punch is outside every window and was accepted for its day.
        "INSERT INTO time_punch_acceptances (tenant_id, punch_id, work_date, accepted_by_membership_id) \
         SELECT $1, id, (punched_at AT TIME ZONE 'Asia/Riyadh')::date, $3 FROM time_punches WHERE tenant_id = $1",
        // T-0265 S1b: the seed employee muted the "shift starts soon" reminder.
        "INSERT INTO time_punch_reminder_mutes (tenant_id, employee_id, before_start) \
         SELECT $1, id, true FROM employees WHERE tenant_id = $1",
        // T-0242 S4: the seed employee acknowledged the self-punch notice, and a manual legal hold on him.
        "INSERT INTO privacy_notice_acks (tenant_id, employee_id, notice_key, text_version, channel, shown_at) \
         SELECT $1, id, 'time.self_punch', '0123456789abcdef0123456789abcdef', 'WEB', now() FROM employees WHERE tenant_id = $1",
        "INSERT INTO privacy_legal_holds (tenant_id, employee_id, source, reason, placed_by_membership_id) \
         SELECT $1, id, 'MANUAL', 'Seed case', $3 FROM employees WHERE tenant_id = $1",
        // T-0242 S3: every seed employee's phone, bound by itself.
        "INSERT INTO time_devices (tenant_id, employee_id, key_hash, status, origin, bound_at) \
         SELECT $1, id, sha256(convert_to(id::text, 'UTF8')), 'ACTIVE', 'FIRST_BIND', now() FROM employees WHERE tenant_id = $1",
        "INSERT INTO time_punch_location_groups (tenant_id, name_ar, name_en) VALUES ($1, 'مواقع تجريبية', 'Seed sites')",
        "INSERT INTO time_punch_location_group_items (tenant_id, group_id, work_location_id, side) \
         SELECT $1, g.id, l.id, 'BOTH' FROM time_punch_location_groups g JOIN work_locations l ON l.tenant_id = g.tenant_id \
         WHERE g.tenant_id = $1",
        "INSERT INTO time_punch_policy_overrides (tenant_id, employee_id, policy_id, set_by_membership_id) \
         SELECT $1, e.id, p.id, $3 FROM employees e JOIN time_policies p ON p.tenant_id = e.tenant_id WHERE e.tenant_id = $1",
        // T-0172: a group managed by the seed employee, who is also named in it.
        "INSERT INTO employee_groups (tenant_id, name_ar, name_en, kind, manager_employee_id) \
         SELECT $1, 'مجموعة', 'Seed group', 'STATIC', id FROM employees WHERE tenant_id = $1 LIMIT 1",
        "INSERT INTO employee_group_people (tenant_id, group_id, employee_id, mode) \
         SELECT $1, g.id, e.id, 'INCLUDE' FROM employee_groups g JOIN employees e ON e.tenant_id = g.tenant_id \
         WHERE g.tenant_id = $1",
        // T-0240: the seed employee is also an extra manager of that group.
        "INSERT INTO employee_group_managers (tenant_id, group_id, employee_id) \
         SELECT $1, g.id, e.id FROM employee_groups g JOIN employees e ON e.tenant_id = g.tenant_id \
         WHERE g.tenant_id = $1 LIMIT 1",
        // T-0144: one period of the seed shift and one special case.
        "INSERT INTO time_shift_periods (tenant_id, shift_id, weekday, seq, start_time, end_time, ends_next_day) \
         SELECT $1, id, 7, 1, TIME '08:00', TIME '17:00', false FROM time_shifts WHERE tenant_id = $1",
        "INSERT INTO time_employee_rules (tenant_id, employee_id, punch_exempt, ramadan_reduced, effective_from, \
         reason_code) SELECT $1, id, true, false, DATE '2026-03-01', 'SENIOR' FROM employees WHERE tenant_id = $1",
        // T-0121 payroll tables: a GOSI rate, a component, a run with an entry and a payslip.
        "INSERT INTO payroll_gosi_rates (tenant_id, regime, effective_from, employee_rate_bp, employer_rate_bp, max_wage) \
         VALUES ($1, 'SAUDI_LEGACY', DATE '2000-01-01', 975, 1175, 4500000)",
        "INSERT INTO payroll_pay_components (tenant_id, employee_id, code, name_ar, name_en, amount, effective_from) \
         SELECT $1, id, 'TRANSPORT', 'بدل نقل', 'Transport', 50000, DATE '2026-01-01' FROM employees WHERE tenant_id = $1",
        // The component above made its item in payroll_allowances (trigger of 0129).
        // Switched off, so the trigger of 0131 makes its row in payroll_item_settings.
        "INSERT INTO payroll_ready_entry_types (tenant_id, kind, code, description, stopped_at, created_by_membership_id) \
         VALUES ($1, 'ADDITION', 'BONUS', 'Seed', now(), $3)",
        "INSERT INTO payroll_entry_names (tenant_id, kind, name_ar, name_en, match_key, match_key_en, \
         created_by_membership_id) VALUES ($1, 'DEDUCTION', 'عجز الصندوق', 'Till shortage', 'عجز الصندوق', \
         'till shortage', $3)",
        "INSERT INTO payroll_runs (tenant_id, legal_entity_id, period_start, period_end, created_by_membership_id) \
         SELECT $1, legal_entity_id, DATE '2026-03-01', DATE '2026-03-31', $3 FROM employees WHERE tenant_id = $1 LIMIT 1",
        "INSERT INTO payroll_run_entries (tenant_id, run_id, employee_id, kind, code, overtime_minutes, created_by_membership_id) \
         SELECT $1, r.id, e.id, 'OVERTIME', 'OVERTIME', 60, $3 FROM payroll_runs r JOIN employees e ON e.tenant_id = r.tenant_id \
         WHERE r.tenant_id = $1",
        "INSERT INTO payroll_run_entry_files (tenant_id, run_id, saved_by_membership_id, saved, already_saved, refused) \
         SELECT $1, r.id, $3, 1, 0, 0 FROM payroll_runs r WHERE r.tenant_id = $1",
        "INSERT INTO payroll_run_notes (tenant_id, run_id, employee_id, body, created_by_membership_id) \
         SELECT $1, r.id, e.id, 'Synthetic', $3 FROM payroll_runs r JOIN employees e ON e.tenant_id = r.tenant_id \
         WHERE r.tenant_id = $1",
        "INSERT INTO payroll_late_joiners (tenant_id, run_id, employee_id, month_start, decided_in_month, joined_on, decision, amount, items, employed_days, decided_by_membership_id) \
         SELECT $1, r.id, e.id, r.period_start, (r.period_start + interval '1 month')::date, r.period_start, 'PAY', 100, '[]', 31, $3 FROM payroll_runs r \
         JOIN employees e ON e.tenant_id = r.tenant_id WHERE r.tenant_id = $1",
        "INSERT INTO payroll_late_leave_left (tenant_id, run_id, employee_id, days_x100, amount, facts_digest, reason, left_by_membership_id) \
         SELECT $1, r.id, e.id, 100, -100, repeat('a', 64), 'Synthetic reason', $3 FROM payroll_runs r \
         JOIN employees e ON e.tenant_id = r.tenant_id WHERE r.tenant_id = $1",
        "INSERT INTO payroll_outside_payments (tenant_id, run_id, employee_id, code, amount, paid_on, idempotency_key, recorded_by_membership_id) \
         SELECT $1, r.id, e.id, 'BONUS', 100, DATE '2026-03-31', gen_random_uuid(), $3 FROM payroll_runs r \
         JOIN employees e ON e.tenant_id = r.tenant_id WHERE r.tenant_id = $1",
        "INSERT INTO payroll_payslips (tenant_id, run_id, employee_id, employee_code, days_in_period, employed_days, \
         gross_amount, deduction_amount, net_amount, employer_contribution, lines, facts) \
         SELECT $1, r.id, e.id, e.employee_code, 31, 31, 100000, 0, 100000, 0, '[]', '{}' \
         FROM payroll_runs r JOIN employees e ON e.tenant_id = r.tenant_id WHERE r.tenant_id = $1",
        // T-0203: a correction of that payslip.
        "INSERT INTO payroll_payslip_corrections (tenant_id, run_id, employee_id, seq, wrong_lines, right_lines, \
         net_difference, employer_difference, reason, created_by_membership_id) \
         SELECT tenant_id, run_id, employee_id, 1, '[]', '[]', 100, 0, 'Synthetic reason', $3 \
         FROM payroll_payslips WHERE tenant_id = $1 LIMIT 1",
        // T-0244 S2: a copy of that payslip, as a reopening keeps it.
        "INSERT INTO payroll_reopened_payslips (tenant_id, run_id, reopen_count, employee_id, employee_code, \
         gross_amount, deduction_amount, net_amount, employer_contribution, lines, facts, warnings, locked_at) \
         SELECT tenant_id, run_id, 1, employee_id, employee_code, gross_amount, deduction_amount, net_amount, \
         employer_contribution, lines, facts, warnings, now() FROM payroll_payslips WHERE tenant_id = $1 LIMIT 1",
        // T-0229: a court decision about his deductions, and his consent to an attendance difference.
        "INSERT INTO payroll_court_decisions (tenant_id, employee_id, reference, decided_on, share_bp, \
         created_by_membership_id) SELECT $1, id, 'SYN-1', DATE '2026-01-01', 6000, $3 FROM employees \
         WHERE tenant_id = $1 LIMIT 1",
        // T-0244 S7: a part of his salary held from March on a court order, and that payslip left out of its run with
        // the hold.
        "INSERT INTO payroll_salary_holds (tenant_id, employee_id, from_month, reason_code, document_reference, \
         month_amount, debt_kind, reason, created_by_membership_id) SELECT $1, id, DATE '2026-03-01', 'COURT_ORDER', \
         'SYN-COURT-1', 50000, 'NAFAQA', 'Synthetic hold reason', $3 FROM employees WHERE tenant_id = $1 LIMIT 1",
        "INSERT INTO payroll_run_exclusions (tenant_id, run_id, employee_id, reason_code, hold_id) \
         SELECT h.tenant_id, p.run_id, p.employee_id, 'SALARY_HELD', h.id FROM payroll_salary_holds h \
         JOIN payroll_payslips p ON p.tenant_id = h.tenant_id AND p.employee_id = h.employee_id \
         WHERE h.tenant_id = $1 LIMIT 1",
        // T-0250 S1: the runs above made the default pay group of the legal entity (one row per table); an employee
        // placed in it from 2030-01.
        "INSERT INTO payroll_pay_group_members (tenant_id, employee_id, legal_entity_id, pay_group_id, from_month) \
         SELECT $1, e.id, g.legal_entity_id, g.id, DATE '2030-01-01' FROM payroll_pay_groups g, employees e \
         WHERE g.tenant_id = $1 AND e.tenant_id = $1 AND g.is_default LIMIT 1",
        // T-0250 S3: a payroll manager of that group.
        "INSERT INTO payroll_pay_group_managers (tenant_id, pay_group_id, membership_id, role, created_by_membership_id) \
         SELECT $1, id, $3, 'RUN_VIEWER', $3 FROM payroll_pay_groups WHERE tenant_id = $1 AND is_default LIMIT 1",
        // T-0290 S-C: what the company states about settlements, and that group about leave pay.
        "INSERT INTO eos_settlement_settings (tenant_id, final_needs_sheet, updated_by_membership_id) VALUES ($1, true, $3)",
        "INSERT INTO eos_group_leave_pay (tenant_id, pay_group_id, basis, allowance_codes, updated_by_membership_id) \
         SELECT $1, id, 'BASIC_PLUS', '{HOUSING}', $3 FROM payroll_pay_groups WHERE tenant_id = $1 AND is_default LIMIT 1",
        // T-0290 S-B: that group states a formula for its leave balance.
        "INSERT INTO eos_settlement_formulas (tenant_id, pay_group_id, formula, effective_from, seq, parts, created_by_membership_id) \
         SELECT $1, id, 'LEAVE_BALANCE', DATE '2026-01-01', 1, '[{\"type\": \"VARIABLE\", \"key\": \"LEAVE_WAGE\"}]', $3 \
         FROM payroll_pay_groups WHERE tenant_id = $1 AND is_default LIMIT 1",
        // T-0251 S1: the company states its payroll day basis (the built-in value).
        "INSERT INTO payroll_calculation_settings (tenant_id, day_basis) VALUES ($1, 'DAYS_30')",
        // T-0282: the ticket policy and one cost.
        "INSERT INTO payroll_ticket_policies (tenant_id, pays, version) VALUES ($1, 'YEARLY', 1)",
        // T-0280 S4c: a legal entity states the largest loan.
        "INSERT INTO loan_entity_policies (tenant_id, legal_entity_id, max_wage_multiple) \
         SELECT $1, id, 3 FROM legal_entities WHERE tenant_id = $1 LIMIT 1",
        "INSERT INTO payroll_ticket_costs (tenant_id, nationality, amount) VALUES ($1, 'EGY', 90000)",
        // T-0283: a trip policy with a city and an employee.
        "INSERT INTO payroll_trip_cities (tenant_id, name, name_key) VALUES ($1, 'Synthetic city', 'synthetic city')",
        "INSERT INTO payroll_trip_policies (tenant_id, name, name_key) VALUES ($1, 'Synthetic trips', 'synthetic trips')",
        "INSERT INTO payroll_trip_policy_destinations (tenant_id, policy_id, city_id, position, travel_days, accommodation, \
         transport, food) SELECT $1, p.id, c.id, 1, 1, 100, 100, 100 FROM payroll_trip_policies p, payroll_trip_cities c \
         WHERE p.tenant_id = $1 AND c.tenant_id = $1",
        "INSERT INTO payroll_trip_policy_employees (tenant_id, policy_id, employee_id) \
         SELECT $1, p.id, e.id FROM payroll_trip_policies p, employees e WHERE p.tenant_id = $1 AND e.tenant_id = $1 LIMIT 1",
        // T-0270: a trip of that employee, and its days.
        "INSERT INTO payroll_trips (tenant_id, employee_id, city_id, first_day, last_day, purpose, accommodation, transport, \
         food, requested_by_membership_id) \
         SELECT $1, e.id, c.id, DATE '2030-02-01', DATE '2030-02-01', 'Synthetic trip', true, true, true, $3 \
         FROM (SELECT id FROM employees WHERE tenant_id = $1 LIMIT 1) e, payroll_trip_cities c \
         WHERE c.tenant_id = $1",
        "INSERT INTO time_trip_days (tenant_id, employee_id, trip_id, first_day, last_day) \
         SELECT tenant_id, employee_id, id, first_day, last_day FROM payroll_trips WHERE tenant_id = $1 LIMIT 1",
        // T-0297: the tickets of an employee for a year.
        "INSERT INTO payroll_ticket_requests (tenant_id, employee_id, year, family_members, requested_by_membership_id) \
         SELECT $1, id, 2029, 1, $3 FROM employees WHERE tenant_id = $1 LIMIT 1",
        // T-0288: one month of the default pay group ends earlier.
        "INSERT INTO payroll_pay_group_windows (tenant_id, pay_group_id, month, ends_on) \
         SELECT $1, id, DATE '2030-01-01', DATE '2030-01-20' FROM payroll_pay_groups WHERE tenant_id = $1 AND is_default LIMIT 1",
        // T-0285: an hour policy with an employee.
        "INSERT INTO payroll_hour_policies (tenant_id, name_ar, name_ar_key, hours) VALUES ($1, 'Synthetic hours', 'synthetic hours', 8)",
        "INSERT INTO payroll_hour_policy_employees (tenant_id, policy_id, employee_id) \
         SELECT $1, p.id, e.id FROM payroll_hour_policies p, employees e WHERE p.tenant_id = $1 AND e.tenant_id = $1 LIMIT 1",
        // T-0244 S5 safeguards: a penalty the skipped month gave back.
        "INSERT INTO payroll_skip_items (tenant_id, run_id, skipped_at, kind, item_id, employee_id, amount) \
         SELECT $1, r.id, now(), 'PENALTY', gen_random_uuid(), e.id, 100 FROM payroll_runs r, employees e \
         WHERE r.tenant_id = $1 AND e.tenant_id = $1 LIMIT 1",
        "INSERT INTO payroll_difference_consents (tenant_id, employee_id, month, amount, difference_ids, consent_on, \
         created_by_membership_id) SELECT $1, id, DATE '2026-01-01', -100, ARRAY[gen_random_uuid()], \
         DATE '2026-02-01', $3 FROM employees WHERE tenant_id = $1 LIMIT 1",
        // T-0122 loans + end of service: a loan with its installment held by the run, the rules, a draft.
        "INSERT INTO loans (tenant_id, employee_id, kind, principal, installment_count, first_month, \
         requested_by_membership_id) SELECT $1, id, 'LOAN', 120000, 1, DATE '2026-03-01', $3 FROM employees WHERE tenant_id = $1",
        // T-0280 S4c: a legal entity states the type this loan was given (0130 makes it with the first loan).
        "INSERT INTO loan_type_entities (tenant_id, loan_type_id, legal_entity_id, stopped) \
         SELECT $1, t.id, l.id, false FROM loan_types t, legal_entities l WHERE t.tenant_id = $1 AND l.tenant_id = $1 LIMIT 1",
        "INSERT INTO loan_installments (tenant_id, loan_id, seq, due_month, amount) \
         SELECT $1, id, 1, DATE '2026-03-01', 120000 FROM loans WHERE tenant_id = $1",
        "UPDATE loan_installments SET payroll_run_id = (SELECT id FROM payroll_runs WHERE tenant_id = $1 LIMIT 1) \
         WHERE tenant_id = $1",
        // T-0154 loans lifecycle: a change request, a payment and a timeline event of the loan.
        "INSERT INTO loan_change_requests (tenant_id, loan_id, employee_id, kind, requested_by_membership_id) \
         SELECT $1, id, employee_id, 'POSTPONE', $3 FROM loans WHERE tenant_id = $1 LIMIT 1",
        "INSERT INTO loan_payments (tenant_id, loan_id, amount, paid_on, method, effect, recorded_by_membership_id) \
         SELECT $1, id, 100, DATE '2026-03-15', 'CASH', 'FULL', $3 FROM loans WHERE tenant_id = $1 LIMIT 1",
        "INSERT INTO loan_events (tenant_id, loan_id, kind, actor_membership_id) \
         SELECT $1, id, 'CHANGE_REQUESTED', $3 FROM loans WHERE tenant_id = $1 LIMIT 1",
        // T-0279: a skipped month of the loan.
        "INSERT INTO loan_skipped_months (tenant_id, loan_id, month, amount, counted, skipped_by_membership_id) \
         SELECT $1, id, DATE '2026-02-01', 120000, false, $3 FROM loans WHERE tenant_id = $1 LIMIT 1",
        // T-0279 S3: a text added to the loan.
        "INSERT INTO loan_additions (tenant_id, loan_id, field, body, added_by_membership_id) \
         SELECT $1, id, 'GUARANTORS', 'Synthetic', $3 FROM loans WHERE tenant_id = $1 LIMIT 1",
        // T-0228: his answer about the loan.
        "INSERT INTO loan_consents (tenant_id, loan_id, seq, answer, principal, installment, month, together, \
         monthly_wage, share_bp, limit_bp, loans, answered_by_membership_id) \
         SELECT $1, id, 1, 'AGREED', 120000, 120000, DATE '2026-03-01', 120000, 500000, 2400, 1000, '[]', $3 \
         FROM loans WHERE tenant_id = $1 LIMIT 1",
        // T-0196: a correction of the payout record.
        "INSERT INTO loan_disbursement_corrections (tenant_id, loan_id, seq, paid_on, method, reason, \
         corrected_by_membership_id) SELECT $1, id, 1, DATE '2026-03-14', 'CASH', 'Synthetic reason', $3 \
         FROM loans WHERE tenant_id = $1 LIMIT 1",
        "INSERT INTO eos_rules (tenant_id, effective_from, rules) VALUES ($1, DATE '2005-01-01', '{\"days_per_year\": 365}')",
        // T-0290 (0160): a correction of that version.
        "INSERT INTO eos_rule_corrections (tenant_id, rules_id, seq, rules, reason, created_by_membership_id) \
         SELECT $1, id, 1, '{\"days_per_year\": 365}', 'Synthetic reason', $3 FROM eos_rules WHERE tenant_id = $1",
        "INSERT INTO eos_settlements (tenant_id, employee_id, termination_type, last_working_day, service_days, wage_base, \
         award_amount, leave_encashment, loan_deduction, net_amount, calculation, created_by_membership_id) \
         SELECT $1, id, 'CONTRACT_END', DATE '2026-12-31', 365, 100000, 50000, 0, 0, 50000, '{}', $3 \
         FROM employees WHERE tenant_id = $1",
        // T-0290 S-G (0158): what somebody put into it by hand, while it is a DRAFT.
        "INSERT INTO eos_settlement_entries (tenant_id, settlement_id, kind, code, name_ar, amount, note, idempotency_key, created_by_membership_id) \
         SELECT tenant_id, id, 'ADDITION', 'SYNTHETIC', 'إضافة', 100, 'Synthetic', gen_random_uuid(), $3 FROM eos_settlements WHERE tenant_id = $1",
        // T-0290 (0181): that entry pays a trip.
        "INSERT INTO eos_settlement_requests (tenant_id, settlement_id, entry_id, request_kind, request_id, first_day, last_day) \
         SELECT tenant_id, settlement_id, id, 'BUSINESS_TRIP', gen_random_uuid(), DATE '2026-12-01', DATE '2026-12-02' \
         FROM eos_settlement_entries WHERE tenant_id = $1",
        "INSERT INTO eos_settlement_edits (tenant_id, settlement_id, part, calculated, amount, reason, edited_by_membership_id) \
         SELECT tenant_id, id, 'AWARD', 100, 90, left('Synthetic reason ' || 'Synthetic', 300), $3 FROM eos_settlements WHERE tenant_id = $1",
        "INSERT INTO eos_settlement_remarks (tenant_id, settlement_id, body, idempotency_key, created_by_membership_id) \
         SELECT tenant_id, id, left('Synthetic', 300), gen_random_uuid(), $3 FROM eos_settlements WHERE tenant_id = $1",
        // T-0290 S-SHEET (0170): its attendance sheet was asked for.
        "INSERT INTO eos_settlement_sheets (tenant_id, settlement_id, asked_by_membership_id) \
         SELECT tenant_id, id, $3 FROM eos_settlements WHERE tenant_id = $1",
        // T-0152: an exit case of each employee, with its history row.
        "INSERT INTO exit_cases (tenant_id, employee_id, initiated_by, legal_reason, notice_date, last_working_day, \
         notice_required_days, notice_given_days, created_by_membership_id) \
         SELECT $1, id, 'NONE', 'FIXED_TERM_END', DATE '2026-12-01', DATE '2026-12-31', 0, 30, $3 \
         FROM employees WHERE tenant_id = $1",
        "INSERT INTO exit_case_events (tenant_id, case_id, kind, actor_membership_id) \
         SELECT $1, id, 'CREATED', $3 FROM exit_cases WHERE tenant_id = $1",
        // T-0257: a waiting resignation request of each employee.
        "INSERT INTO resignation_requests (tenant_id, employee_id, requested_on, last_working_day, reason_code, \
         notice_required_days, notice_given_days, notice_shortfall_days, requested_by_membership_id) \
         SELECT $1, id, DATE '2026-12-01', DATE '2026-12-31', 'PERSONAL', 30, 30, 0, $3 \
         FROM employees WHERE tenant_id = $1",
        // T-0111 files: one file waiting for its bytes and one link to it.
        "INSERT INTO files (tenant_id, owner_type, owner_id, file_name, content_type, size_bytes, sha256, \
         uploaded_by_membership_id) VALUES ($1, 'fixture', gen_random_uuid(), 'fixture.pdf', 'application/pdf', 10, \
         sha256('fixture'::bytea), $3)",
        "INSERT INTO file_links (tenant_id, file_id, membership_id, token_hash, expires_at) \
         SELECT tenant_id, id, $3, sha256(convert_to($1::text, 'UTF8')), now() + interval '1 minute' \
         FROM files WHERE tenant_id = $1 LIMIT 1",
        // T-0244 S4 follow-ups (0107): that file as an employee's payslip PDF made by the queued operation.
        "INSERT INTO payroll_payslip_files (tenant_id, operation_id, run_id, employee_id, employee_code, file_id, \
         owner_ref, run_calculated_at, made_while_locked) \
         SELECT f.tenant_id, o.id, gen_random_uuid(), e.id, e.employee_code, f.id, f.owner_id, now(), false \
         FROM files f, async_operations o, employees e WHERE f.tenant_id = $1 AND o.tenant_id = $1 \
         AND e.tenant_id = $1 LIMIT 1",
        // T-0123 letters: a template and an ISSUED letter (written the way the decision job does;
        // the verification hash derives from the tenant id, so it is unique across tenants).
        "INSERT INTO letter_templates (tenant_id, letter_type, language, title, body) \
         VALUES ($1, 'SALARY_CERTIFICATE', 'AR', 'Fixture', 'Fixture {{employee.name}}')",
        "INSERT INTO hr_letters (tenant_id, employee_id, letter_type, language, requested_by_membership_id) \
         SELECT $1, id, 'SALARY_CERTIFICATE', 'AR', $3 FROM employees WHERE tenant_id = $1 LIMIT 1",
        "UPDATE hr_letters SET status = 'ISSUED', decided_at = now(), issued_at = now(), issued_on = DATE '2026-12-12', \
         template_id = (SELECT id FROM letter_templates WHERE tenant_id = $1 LIMIT 1), pdf = '\\x255044462d'::bytea, \
         pdf_sha256 = sha256('\\x255044462d'::bytea), verification_hash = sha256(convert_to($1::text, 'UTF8')) \
         WHERE tenant_id = $1",
        // T-0176 S1: a company letter kind and version 1 of its English wording.
        "INSERT INTO letter_kinds (tenant_id, code, origin, name_ar, name_en) \
         VALUES ($1, 'co_seed', 'COMPANY', 'نوع', 'Seed kind')",
        "INSERT INTO letter_template_versions (tenant_id, kind_code, language, version_no, title, body) \
         VALUES ($1, 'co_seed', 'EN', 1, 'Seed', 'Seed {{employee.name}}')",
        // T-0176 S2: the company's letter number series and its counter.
        "INSERT INTO letter_number_series (tenant_id, prefix, year_basis, padding) \
         VALUES ($1, 'SEED', 'GREGORIAN', 4)",
        "INSERT INTO letter_number_counters (tenant_id, series_id, year, next_value) \
         SELECT tenant_id, id, 2026, 1 FROM letter_number_series WHERE tenant_id = $1 AND prefix = 'SEED'",
        // T-0124 custody + discipline: an asset with its OPEN assignment, a violation type and an
        // approved deduction held by the run.
        "INSERT INTO custody_assets (tenant_id, asset_code, category, name, value, status) \
         VALUES ($1, 'SEED-LT-1', 'LAPTOP', 'Seed laptop', 450000, 'ASSIGNED')",
        "INSERT INTO custody_assignments (tenant_id, asset_id, employee_id, assigned_on, condition_out) \
         SELECT $1, a.id, e.id, DATE '2026-02-01', 'GOOD' FROM custody_assets a JOIN employees e ON e.tenant_id = a.tenant_id \
         WHERE a.tenant_id = $1",
        // T-0154 B2 custody lifecycle: a type, the undertaking and a request for an item.
        "INSERT INTO custody_types (tenant_id, category, name_ar, name_en) VALUES ($1, 'LAPTOP', 'حاسب', 'Seed type')",
        "INSERT INTO custody_undertakings (tenant_id, version, text_ar, text_en) \
         VALUES ($1, 1, 'Seed undertaking', 'Seed undertaking')",
        "INSERT INTO custody_requests (tenant_id, employee_id, kind, type_id, wanted_on, requested_by_membership_id) \
         SELECT $1, e.id, 'ISSUE', t.id, DATE '2027-01-01', $3 FROM custody_types t JOIN employees e ON e.tenant_id = t.tenant_id \
         WHERE t.tenant_id = $1",
        "INSERT INTO custody_damage_cases (tenant_id, assignment_id, employee_id, cause, description, estimated_cost, \
         opened_by_membership_id) SELECT $1, id, employee_id, 'DAMAGED', 'Synthetic damage', 1000, $3 \
         FROM custody_assignments WHERE tenant_id = $1 LIMIT 1",
        "INSERT INTO discipline_violation_types (tenant_id, code, category, name_ar, name_en, penalties) \
         VALUES ($1, 'seed_late', 'WORK_HOURS', 'تأخر', 'Late', \
         '[{\"kind\": \"WRITTEN_WARNING\"}, {\"kind\": \"DEDUCTION\", \"deduction_bp\": 500}, \
           {\"kind\": \"DEDUCTION\", \"deduction_bp\": 1000}, {\"kind\": \"DEDUCTION\", \"deduction_bp\": 2000}]')",
        "INSERT INTO discipline_violations (tenant_id, employee_id, violation_code, occurred_on, discovered_on, prior_count, \
         occurrence, penalty_kind, deduction_bp, daily_wage, deduction_amount, investigation_notes, status) \
         SELECT $1, id, 'seed_late', DATE '2026-03-02', DATE '2026-03-02', 1, 2, 'DEDUCTION', 500, 16667, 833, 'Seed', \
         'APPROVED' FROM employees WHERE tenant_id = $1",
        "UPDATE discipline_violations SET deduct_month = DATE '2026-03-01', \
         payroll_run_id = (SELECT id FROM payroll_runs WHERE tenant_id = $1 LIMIT 1) WHERE tenant_id = $1",
        // T-0142: the employee's statement on it and his objection to it.
        "INSERT INTO discipline_violation_responses (tenant_id, violation_id, employee_id, statement, statement_at) \
         SELECT tenant_id, id, employee_id, 'Seed statement', now() FROM discipline_violations WHERE tenant_id = $1",
        "INSERT INTO discipline_objections (tenant_id, violation_id, employee_id, filed_by_membership_id, text, \
         objection_deadline, answer_due_on) \
         SELECT tenant_id, id, employee_id, $3, 'Seed objection', DATE '2026-12-31', DATE '2027-01-15' \
         FROM discipline_violations WHERE tenant_id = $1",
        "INSERT INTO discipline_categories (tenant_id, code, name_ar, name_en) VALUES ($1, 'SEED', 'فئة', 'Seed category')",
        "INSERT INTO discipline_severities (tenant_id, code, name_ar, name_en, position) VALUES ($1, 'SEED', 'درجة', 'Seed severity', 10)",
        // T-0299: an exemption from it, and a report that waits (the counters come from the triggers).
        "INSERT INTO discipline_exemptions (tenant_id, violation_id, employee_id, reason, exempted_by_membership_id, \
         given_up_amount, taken_amount) \
         SELECT tenant_id, id, employee_id, 'Seed exemption', $3, 0, 0 FROM discipline_violations WHERE tenant_id = $1",
        "INSERT INTO discipline_reports (tenant_id, employee_id, violation_code, occurred_on, reported_on, description, \
         reported_by_membership_id) \
         SELECT $1, id, 'seed_late', DATE '2026-03-03', DATE '2026-03-03', 'Seed', $3 FROM employees WHERE tenant_id = $1",
        // T-0119 today tables: one alert about the employee and the owner's receipt of it.
        "INSERT INTO today_alerts (tenant_id, kind, threshold_days, employee_id, subject_id, detail_code, due_date) \
         SELECT $1, 'DOCUMENT_EXPIRING', 30, e.id, d.id, d.document_type, d.expiry_date \
         FROM identity_documents d JOIN employees e ON e.tenant_id = d.tenant_id AND e.id = d.employee_id \
         WHERE d.tenant_id = $1",
        "INSERT INTO today_alert_receipts (tenant_id, alert_id, membership_id, read_at) \
         SELECT $1, id, $3, now() FROM today_alerts WHERE tenant_id = $1",
        // T-0173: the owner's e-mail preferences and the company's sending server.
        "INSERT INTO email_preferences (tenant_id, membership_id, language) VALUES ($1, $3, 'AR')",
        "INSERT INTO email_transports (tenant_id, host, port, security, username, from_address) \
         VALUES ($1, 'smtp.example.test', 587, 'STARTTLS', 'seed', 'hr@example.test')",
        // T-0130: one notification for the owner.
        "INSERT INTO notifications (tenant_id, recipient_membership_id, kind, entity_type, entity_id, dedupe_key) \
         VALUES ($1, $3, 'LETTER_READY', 'HR_LETTER', gen_random_uuid(), 'seed')",
        // T-0173 S2: one mail of that notice, its item, and one refused address of the owner.
        "INSERT INTO email_outbox (tenant_id, membership_id, purpose, kind_counts) \
         VALUES ($1, $3, 'NOTICE', '{\"LETTER_READY\": 1}')",
        "INSERT INTO email_outbox_items (tenant_id, outbox_id, notification_id) \
         SELECT $1, o.id, n.id FROM email_outbox AS o, notifications AS n WHERE o.tenant_id = $1 AND n.tenant_id = $1",
        "INSERT INTO email_suppressions (tenant_id, membership_id, reason, address_sha256) \
         VALUES ($1, $3, 'PERMANENT_REFUSAL', sha256(convert_to('seed-' || $1::text, 'UTF8')))",
        // T-0148: a template, a rule, a series with its first task, the counter, and the task's
        // checklist item, comment and timeline event.
        "INSERT INTO task_templates (tenant_id, name_ar, name_en, title_pattern) VALUES ($1, 'قالب', 'Seed', 'Seed')",
        "INSERT INTO task_rules (tenant_id, event_code, name_ar, name_en, lines, enabled) \
         VALUES ($1, 'REQUEST_APPROVED', 'قاعدة', 'Seed', '[{\"title\": \"Seed\"}]', false)",
        "INSERT INTO task_series (tenant_id, creator_membership_id, frequency, next_due_on, lead_days) \
         VALUES ($1, $3, 'DAILY', DATE '2026-12-31', 3)",
        "INSERT INTO task_counters (tenant_id, year, last_value) VALUES ($1, 2026, 1)",
        "INSERT INTO tasks (tenant_id, number, title, source, creator_membership_id, assignee_membership_id, proof_mode, \
         series_id, due_on) \
         SELECT $1, 'TSK-2026-000001', 'Seed task', 'MANUAL', $3, $3, 'SELF', id, DATE '2026-12-30' \
         FROM task_series WHERE tenant_id = $1",
        "INSERT INTO task_checklist_items (tenant_id, task_id, position, text) \
         SELECT $1, id, 0, 'Seed item' FROM tasks WHERE tenant_id = $1",
        "INSERT INTO task_comments (tenant_id, task_id, author_membership_id, body) \
         SELECT $1, id, $3, 'Seed comment' FROM tasks WHERE tenant_id = $1",
        "INSERT INTO task_events (tenant_id, task_id, kind, actor_membership_id) \
         SELECT $1, id, 'CREATED', $3 FROM tasks WHERE tenant_id = $1",
        // T-0199: a run of the rule and the step that opened the task.
        "INSERT INTO task_rule_runs (tenant_id, rule_id, event_code, source_ref, outcome, plan) \
         SELECT $1, id, 'REQUEST_APPROVED', gen_random_uuid(), 'MATCHED', '{\"lines\": []}' FROM task_rules WHERE tenant_id = $1",
        "INSERT INTO task_rule_steps (tenant_id, run_id, line, outcome, task_id) \
         SELECT $1, r.id, 0, 'OPENED', t.id FROM task_rule_runs r JOIN tasks t ON t.tenant_id = r.tenant_id \
         WHERE r.tenant_id = $1",
        // T-0258 S1 (0113): an exit plan on the seeded rule.
        "INSERT INTO exit_plans (tenant_id, rule_id) SELECT $1, r.id FROM task_rules r WHERE r.tenant_id = $1 \
         AND NOT EXISTS (SELECT 1 FROM exit_plans p WHERE p.tenant_id = r.tenant_id AND p.rule_id = r.id)",
        // T-0209 (0179): a task of the company, opened by the seeded rule.
        "INSERT INTO company_tasks (tenant_id, module, name_ar, name_en, due_days, assignee_kind, assignee_membership_id) \
         VALUES ($1, 'GENERAL', 'مهمة', 'Seed company task', 3, 'PERSON', $3)",
        "INSERT INTO approval_chain_tasks (tenant_id, rule_id, company_task_id, position) \
         SELECT $1, r.id, c.id, 0 FROM task_rules r JOIN company_tasks c ON c.tenant_id = r.tenant_id \
         WHERE r.tenant_id = $1",
        // T-0149 attendance month: the March sheet with one decision, opinion and exclusion, confirmed as version 1
        // with one day; then a late fact (an open difference) and the confirmation in the history.
        "INSERT INTO time_sheets (tenant_id, legal_entity_id, month) \
         SELECT $1, id, DATE '2026-03-01' FROM legal_entities WHERE tenant_id = $1",
        "INSERT INTO time_sheet_decisions (tenant_id, sheet_id, employee_id, work_date, item, decision, facts, reason, \
         decided_by_membership_id) \
         SELECT $1, s.id, e.id, DATE '2026-03-04', 'ABSENCE', 'EXCUSED', '{}', 'Seed', $3 \
         FROM time_sheets s JOIN employees e ON e.tenant_id = s.tenant_id WHERE s.tenant_id = $1",
        "INSERT INTO time_sheet_opinions (tenant_id, sheet_id, employee_id, work_date, item, opinion, \
         given_by_membership_id) \
         SELECT $1, s.id, e.id, DATE '2026-03-04', 'ABSENCE', 'WORKED_OR_EXCUSED', $3 \
         FROM time_sheets s JOIN employees e ON e.tenant_id = s.tenant_id WHERE s.tenant_id = $1",
        "INSERT INTO time_sheet_exclusions (tenant_id, sheet_id, employee_id, reason, excluded_by_membership_id) \
         SELECT $1, s.id, e.id, 'Seed', $3 \
         FROM time_sheets s JOIN employees e ON e.tenant_id = s.tenant_id WHERE s.tenant_id = $1",
        // T-0256 S1: one day of the March sheet marked ready while it is open.
        "INSERT INTO time_sheet_ready_days (tenant_id, sheet_id, work_date, marked_by_membership_id) \
         SELECT $1, id, DATE '2026-03-05', $3 FROM time_sheets WHERE tenant_id = $1",
        "INSERT INTO time_sheet_versions (tenant_id, sheet_id, version_no, closed_through, policy, \
         confirmed_by_membership_id) \
         SELECT $1, id, 1, DATE '2026-03-31', '{}', $3 FROM time_sheets WHERE tenant_id = $1",
        "INSERT INTO time_sheet_days (tenant_id, version_id, employee_id, work_date, status, absence_excused) \
         SELECT $1, v.id, e.id, DATE '2026-03-04', 'ABSENT', true \
         FROM time_sheet_versions v JOIN employees e ON e.tenant_id = v.tenant_id WHERE v.tenant_id = $1",
        // T-0288 S2: somebody whose days stand there from the 2nd on.
        "INSERT INTO time_sheet_people (tenant_id, version_id, employee_id, first_day, last_day) \
         SELECT $1, v.id, e.id, DATE '2026-03-02', DATE '2026-03-31' \
         FROM time_sheet_versions v JOIN employees e ON e.tenant_id = v.tenant_id WHERE v.tenant_id = $1",
        "UPDATE time_sheets SET current_version_id = \
         (SELECT id FROM time_sheet_versions WHERE tenant_id = $1) WHERE tenant_id = $1",
        // T-0288 S2d: and he was paid before it was confirmed.
        "INSERT INTO time_sheet_unpaid_people (tenant_id, version_id, employee_id) \
         SELECT $1, v.id, e.id \
         FROM time_sheet_versions v JOIN employees e ON e.tenant_id = v.tenant_id WHERE v.tenant_id = $1",
        "INSERT INTO time_sheet_differences (tenant_id, version_id, employee_id, work_date, cause, day_after) \
         SELECT $1, v.id, e.id, DATE '2026-03-10', 'LEAVE', '{\"status\": \"ON_LEAVE\"}' \
         FROM time_sheet_versions v JOIN employees e ON e.tenant_id = v.tenant_id WHERE v.tenant_id = $1",
        // T-0290 (0174): the draft settlement of that person leaves it out.
        "INSERT INTO payroll_settlement_differences (tenant_id, settlement_id, difference_id, employee_id, choice, reason, facts_digest, \
         chosen_by_membership_id) \
         SELECT $1, s.id, d.id, d.employee_id, 'LEAVE_OUT', 'Synthetic reason', repeat('0', 64), $3 FROM time_sheet_differences d \
         JOIN eos_settlements s ON s.tenant_id = d.tenant_id AND s.employee_id = d.employee_id WHERE d.tenant_id = $1",
        // T-0290 (0176): and it pays the last day of each.
        "INSERT INTO payroll_settled_days (tenant_id, settlement_id, employee_id, work_date) \
         SELECT tenant_id, id, employee_id, last_working_day FROM eos_settlements WHERE tenant_id = $1",
        // T-0152 S2 (0118): that settlement confirmed and paid (a payment exists only for a CONFIRMED one).
        "UPDATE eos_settlements SET status = 'PENDING_APPROVAL' WHERE tenant_id = $1",
        "UPDATE eos_settlements SET status = 'CONFIRMED', confirmed_at = now() WHERE tenant_id = $1",
        "INSERT INTO eos_settlement_payments (tenant_id, settlement_id, amount, paid_on, method, reference, \
         recorded_by_membership_id) \
         SELECT tenant_id, id, net_amount, DATE '2026-12-31', 'BANK_TRANSFER', 'TRX-1', $3 \
         FROM eos_settlements WHERE tenant_id = $1",
        // T-0152 (0123): that payment reversed.
        "INSERT INTO eos_settlement_payment_reversals (tenant_id, settlement_id, payment_id, reason, idempotency_key, \
         reversed_by_membership_id) SELECT tenant_id, settlement_id, id, 'Synthetic reason', gen_random_uuid(), $3 \
         FROM eos_settlement_payments WHERE tenant_id = $1",
        "INSERT INTO time_sheet_events (tenant_id, sheet_id, kind, version_id, actor_membership_id) \
         SELECT $1, sheet_id, 'CONFIRMED', id, $3 FROM time_sheet_versions WHERE tenant_id = $1",
        // T-0150: last, the run is locked; its payslip was recorded as paid, and that was undone.
        "UPDATE payroll_runs SET status = 'CALCULATED', calculated_at = now() WHERE tenant_id = $1",
        "UPDATE payroll_runs SET status = 'REVIEWED', reviewed_at = now() WHERE tenant_id = $1",
        "UPDATE payroll_runs SET status = 'APPROVED', approved_at = now() WHERE tenant_id = $1",
        "UPDATE payroll_runs SET status = 'LOCKED', locked_at = now() WHERE tenant_id = $1",
        "INSERT INTO payroll_salary_places (tenant_id, run_id, employee_id, amount, state, paid_on, method, reference) \
         SELECT tenant_id, run_id, employee_id, net_amount, 'HANDED_OVER', DATE '2026-04-01', 'BANK_TRANSFER', 'TRX-1' \
         FROM payroll_payslips WHERE tenant_id = $1",
        "INSERT INTO payroll_payment_events (tenant_id, place_id, run_id, employee_id, seq, kind, by_membership_id) \
         SELECT tenant_id, id, run_id, employee_id, 1, 'RECORDED', $3 FROM payroll_salary_places WHERE tenant_id = $1",
        "UPDATE payroll_salary_places SET closed_at = now(), closed_as = 'UNDONE' WHERE tenant_id = $1",
        // T-0261: then a transfer was prepared for it, and cancelled.
        "INSERT INTO payroll_transfers (tenant_id, number, run_id, way, state, recorded_singly, created_by_membership_id) \
         SELECT $1, 1, id, 'DIRECT', 'PREPARED', true, $3 FROM payroll_runs WHERE tenant_id = $1 AND payments_tracked",
        "INSERT INTO payroll_transfer_people (tenant_id, transfer_id, run_id, employee_id, payslip_id, amount) \
         SELECT s.tenant_id, t.id, s.run_id, s.employee_id, s.id, s.net_amount FROM payroll_payslips s \
         JOIN payroll_transfers t ON t.tenant_id = s.tenant_id AND t.run_id = s.run_id WHERE s.tenant_id = $1",
        "UPDATE payroll_transfer_people SET closed_at = now(), closed_as = 'CANCELLED' WHERE tenant_id = $1",
        "UPDATE payroll_transfers SET state = 'CANCELLED', version = 2, cancelled_at = now(), cancelled_by_membership_id = $3, \
         cancel_reason = 'Synthetic reason' WHERE tenant_id = $1",
    ] {
        sqlx::query(statement)
            .bind(tenant)
            .bind(user)
            .bind(membership)
            .execute(&mut *tx)
            .await
            .expect(statement);
    }
    tx.commit().await.expect("commit");
}

/// A tenant with one user (`user-<label>@example.test`), an active membership with role
/// `owner` (the tenant's only role), one demo note, one job, and one row in each Phase 2 schema A
/// table.
pub async fn seed_tenant(db: &TestDb, label: &str) -> Tenant {
    let pool = db.migrator();
    let id = insert_tenant(pool, label).await;
    let user_id = insert_user(pool, &format!("user-{label}@example.test")).await;
    let membership_id = insert_membership(pool, id, user_id, &["owner"]).await;
    insert_note(pool, id, membership_id, &format!("note of {label}")).await;
    // Run-once (max_attempts 1): it also carries the seeded external-write ledger row (T-0110).
    insert_job(pool, id, "demo.echo", 1).await;
    insert_platform_rows(pool, id, user_id, membership_id).await;
    Tenant {
        id,
        user_id,
        membership_id,
    }
}
