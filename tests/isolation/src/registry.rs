//! The suite's registries. The coverage tests (tests/coverage.rs) compare each one with the catalog in
//! BOTH directions: an unregistered object fails CI with its name, and so does a stale entry.
//!
//! Adding a tenant table (3 steps, see README.md): 1. add a [`TenantTable`] row with an insert
//! fixture; 2. add a [`FkProbe`] for each composite FK the table has to another tenant table;
//! 3. run the suite — every SQL-layer test now covers the table for both runtime roles.

/// Binds the five fixture parameters by name, so an insert fixture may use any subset of them:
/// `p.tenant_id`, `p.user_id`, `p.membership_id`, `p.tag` (a fresh lower-case identifier, unique per
/// call: use it for keys and codes) and `p.marker` (the tenant's marker text: use it for free text).
macro_rules! with_params {
    ($($rest:expr),+ $(,)?) => {
        concat!(
            "WITH p AS (SELECT $1::uuid AS tenant_id, $2::uuid AS user_id, $3::uuid AS membership_id, \
             $4::text AS tag, $5::text AS marker) ",
            $($rest),+
        )
    };
}

/// T-0117: two top-level CTEs (after `p`): `l` = a new legal entity of `p.tenant_id`, `e` = a new
/// employee of it (`tenant_id, id`). Use as `with_params!(employee_cte!(), " INSERT … FROM e")`.
macro_rules! employee_cte {
    () => {
        ", l AS (INSERT INTO legal_entities (tenant_id, name_ar, name_en) \
                 SELECT tenant_id, 'منشأة', marker FROM p RETURNING tenant_id, id), \
         e AS (INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
                 family_name_en, nationality, gender, hire_date, legal_entity_id) \
               SELECT l.tenant_id, 'qa_' || p.tag, 'أ', 'ب', p.marker, 'B', 'SAU', 'MALE', DATE '2026-01-01', l.id \
               FROM l, p RETURNING tenant_id, id)"
    };
}

/// T-0292: the number at the end of `tag` (an SQL expression). `World::next_tag` counts it up, so no two rows of a world
/// have the same one. For a unique day, year or version: a draw from a small range meets itself now and then, and
/// the seed then fails with 23505. Every use counts from the same start, so two fixtures of one table cannot meet.
macro_rules! tag_number {
    () => {
        "substring(tag FROM '[0-9]+$')::int"
    };
}

/// T-0148: a task number that no other task of the world has (an SQL expression, `TSK-NNNN-NNNNNN`): the clock in
/// microseconds, which moves on between two INSERTs, in the ten digits the column allows (they repeat after 2.7
/// hours). Two random numbers were once equal in CI. `TSK-9999-999999` never comes out: it is the task of `fixture.rs`.
macro_rules! task_number {
    () => {
        "'TSK-' || overlay(lpad(((extract(epoch FROM clock_timestamp()) * 1000000)::bigint % 9999999999)::text, 10, '0') \
         PLACING '-' FROM 5 FOR 0)"
    };
}

/// T-0148: a top-level CTE (after `p`) `t` = a new SELF manual task of `p.tenant_id` (`tenant_id, id`).
macro_rules! task_cte {
    () => {
        concat!(
            ", t AS (INSERT INTO tasks (tenant_id, number, title, source, creator_membership_id, \
                     assignee_membership_id, proof_mode) \
                     SELECT tenant_id, ",
            task_number!(),
            ", marker, 'MANUAL', membership_id, membership_id, 'SELF' FROM p RETURNING tenant_id, id)"
        )
    };
}

/// T-0199: `r` = a new (disabled) task rule of `p.tenant_id` (`tenant_id, id`).
macro_rules! rule_cte {
    () => {
        ", r AS (INSERT INTO task_rules (tenant_id, event_code, name_ar, name_en, lines, enabled) \
                SELECT tenant_id, 'REQUEST_APPROVED', 'قاعدة', marker, \
                jsonb_build_array(jsonb_build_object('title', marker)), false FROM p RETURNING tenant_id, id)"
    };
}

/// T-0148: the start of a probe INSERT of a SELF manual task of tenant `$2` by membership `$3`; the
/// probe appends `, <probed column>) VALUES (…, $2, <number>, 'probe', 'MANUAL', $3, $3, 'SELF', <value>)`.
macro_rules! task_probe {
    ($column:literal, $value:literal) => {
        concat!(
            "INSERT INTO tasks (tenant_id, number, title, source, creator_membership_id, assignee_membership_id, \
             proof_mode, ",
            $column,
            ") VALUES ($2, ",
            task_number!(),
            ", 'probe', 'MANUAL', $3, $3, 'SELF', ",
            $value,
            ")"
        )
    };
}

/// T-0148: a probe CTE `t` = a new task of tenant `$2` (the parent next to the attacked FK).
macro_rules! task_probe_cte {
    () => {
        concat!(
            "WITH t AS (INSERT INTO tasks (tenant_id, number, title, source, creator_membership_id, \
             assignee_membership_id, proof_mode) VALUES ($2, ",
            task_number!(),
            ", 'probe', 'MANUAL', $3, $3, 'SELF') RETURNING id) "
        )
    };
}

/// T-0149: `l`, `e` ([`employee_cte`]) and `s` = a new open attendance sheet of `l` (`tenant_id, id`).
macro_rules! sheet_cte {
    () => {
        concat!(
            employee_cte!(),
            ", s AS (INSERT INTO time_sheets (tenant_id, legal_entity_id, month) \
                     SELECT tenant_id, id, DATE '2026-02-01' FROM l RETURNING tenant_id, id)"
        )
    };
}

/// T-0149: [`sheet_cte`] plus `v` = its first version, not confirmed yet (`tenant_id, id`).
macro_rules! sheet_version_cte {
    () => {
        concat!(
            sheet_cte!(),
            ", v AS (INSERT INTO time_sheet_versions (tenant_id, sheet_id, version_no, closed_through, policy, \
                     confirmed_by_membership_id) \
                     SELECT s.tenant_id, s.id, 1, DATE '2026-02-28', jsonb_build_object('marker', p.marker), \
                     p.membership_id FROM s, p RETURNING tenant_id, id)"
        )
    };
}

/// T-0149: the start of a probe: `s` = a new open sheet of tenant `$2`, `e` = one of its employees.
macro_rules! sheet_probe_cte {
    () => {
        "WITH s AS (INSERT INTO time_sheets (tenant_id, legal_entity_id, month) \
         SELECT $2, id, DATE '2031-01-01' FROM legal_entities WHERE tenant_id = $2 ORDER BY id LIMIT 1 RETURNING id), \
         e AS (SELECT id FROM employees WHERE tenant_id = $2 ORDER BY id LIMIT 1) "
    };
}

/// T-0150: the start of an INSERT … SELECT over `p` and `f` = one locked payslip that is not paid yet. Without
/// one (no or another tenant context) `f` is all null and the row is still written: the refusal is then RLS.
/// A payslip of 0 is paid to nobody (the amount is above 0), so it is never `f`.
macro_rules! unpaid_payslip {
    () => {
        " FROM p LEFT JOIN LATERAL (SELECT s.id, s.run_id, s.employee_id, s.net_amount FROM payroll_payslips s \
             JOIN payroll_runs r ON r.tenant_id = s.tenant_id AND r.id = s.run_id \
             WHERE r.payments_tracked AND s.net_amount > 0 AND NOT EXISTS (SELECT 1 FROM payroll_salary_places o \
               WHERE o.tenant_id = s.tenant_id AND o.run_id = s.run_id AND o.employee_id = s.employee_id \
                 AND o.closed_at IS NULL) \
               AND NOT EXISTS (SELECT 1 FROM payroll_transfer_people h WHERE h.tenant_id = s.tenant_id \
                 AND h.run_id = s.run_id AND h.employee_id = s.employee_id AND h.closed_at IS NULL) \
             ORDER BY r.period_start, s.run_id, s.employee_id LIMIT 1) AS f ON true"
    };
}

/// A tenant-owned table (RLS on `tenant_id`) and one valid INSERT of a new row as a runtime role
/// writes it (only granted columns, never `id`). The suite runs it:
/// - as the owner, to seed tenants A and B (so every registered table has rows in both);
/// - as each runtime role inside tenant A with tenant B's id (must fail: I-SQL-2) and with A's own id
///   (must succeed: the positive control that proves the failure comes from RLS);
/// - with no / empty / unknown tenant context (must fail: I-SQL-5).
#[derive(Debug, Clone, Copy)]
pub struct TenantTable {
    /// Schema-qualified, as the catalog prints it (`format('%I.%I')`).
    pub name: &'static str,
    pub insert: &'static str,
}

pub const TENANT_TABLES: &[TenantTable] = &[
    // T-0113 approvals: parents (request type, request) are created in the same statement.
    TenantTable {
        name: "public.approval_chains",
        insert: with_params!(
            ", t AS (INSERT INTO approval_request_types (tenant_id, code, name_ar, name_en) \
                    SELECT tenant_id, 'qa_chain_' || tag, 'نوع', marker FROM p RETURNING tenant_id, id) \
             INSERT INTO approval_chains (tenant_id, request_type_id, name, priority, steps) \
             SELECT t.tenant_id, t.id, p.marker, 0, '[{\"actor\": \"ROLE\"}]' FROM t, p"
        ),
    },
    TenantTable {
        name: "public.approval_delegations",
        insert: with_params!(
            "INSERT INTO approval_delegations (tenant_id, from_membership_id, to_membership_id, starts_on, ends_on, \
             created_by_membership_id) SELECT tenant_id, membership_id, membership_id, '2026-12-01', '2026-12-31', \
             membership_id FROM p"
        ),
    },
    // T-0147: a form version of a type created in the same statement.
    TenantTable {
        name: "public.approval_form_versions",
        insert: with_params!(
            ", t AS (INSERT INTO approval_request_types (tenant_id, code, name_ar, name_en) \
                    SELECT tenant_id, 'qa_form_' || tag, 'نوع', marker FROM p RETURNING tenant_id, id) \
             INSERT INTO approval_form_versions (tenant_id, request_type_id, version, fields, created_by_membership_id) \
             SELECT t.tenant_id, t.id, 1, jsonb_build_array(jsonb_build_object('label_en', p.marker)), p.membership_id \
             FROM t, p"
        ),
    },
    TenantTable {
        name: "public.approval_history",
        insert: with_params!(
            ", t AS (INSERT INTO approval_request_types (tenant_id, code, name_ar, name_en) \
                    SELECT tenant_id, 'qa_hist_' || tag, 'نوع', marker FROM p RETURNING tenant_id, id), \
             r AS (INSERT INTO approval_requests (tenant_id, request_type_id, requester_membership_id, subject_ref, \
                    chain_id, chain_version, steps, current_step, assignee_role_code) \
                    SELECT t.tenant_id, t.id, p.membership_id, p.membership_id, gen_random_uuid(), 1, '[]', 1, 'owner' \
                    FROM t, p RETURNING tenant_id, id) \
             INSERT INTO approval_history (tenant_id, request_id, round, event, actor_membership_id, comment) \
             SELECT r.tenant_id, r.id, 1, 'SUBMIT', p.membership_id, p.marker FROM r, p"
        ),
    },
    TenantTable {
        name: "public.approval_request_types",
        insert: with_params!(
            "INSERT INTO approval_request_types (tenant_id, code, name_ar, name_en) \
             SELECT tenant_id, 'qa_' || tag, 'نوع', marker FROM p"
        ),
    },
    TenantTable {
        name: "public.approval_requests",
        insert: with_params!(
            ", t AS (INSERT INTO approval_request_types (tenant_id, code, name_ar, name_en) \
                    SELECT tenant_id, 'qa_req_' || tag, 'نوع', marker FROM p RETURNING tenant_id, id) \
             INSERT INTO approval_requests (tenant_id, request_type_id, requester_membership_id, subject_ref, \
             chain_id, chain_version, steps, current_step, assignee_role_code, facts) \
             SELECT t.tenant_id, t.id, p.membership_id, p.membership_id, gen_random_uuid(), 1, '[]', 1, 'owner', \
                    jsonb_build_object('marker', p.marker) FROM t, p"
        ),
    },
    // T-0244 S4 (0102): a queued operation needs a job of the same tenant (composite FK): the fixture creates it first.
    TenantTable {
        name: "public.async_operations",
        insert: with_params!(
            ", j AS (INSERT INTO jobs (tenant_id, kind, payload) \
                    SELECT tenant_id, 'demo.echo', jsonb_build_object('marker', marker) FROM p \
                    RETURNING tenant_id, id) \
             INSERT INTO async_operations (tenant_id, kind, idempotency_key, subject_id, request, \
                    requested_by_membership_id, job_id) \
             SELECT j.tenant_id, 'demo.echo', gen_random_uuid(), gen_random_uuid(), jsonb_build_object('marker', p.marker), \
                    p.membership_id, j.id FROM j, p"
        ),
    },
    TenantTable {
        name: "public.audit_events",
        insert: with_params!(
            "INSERT INTO audit_events (tenant_id, actor_kind, actor_user_id, actor_membership_id, action, entity_type, after_data) \
             SELECT tenant_id, 'USER', user_id, membership_id, 'qa.isolation.create', 'qa_fixture', \
                    jsonb_build_object('marker', marker) FROM p"
        ),
    },
    // T-0117 people tables: every fixture creates its own parents first (CTE), so with B's id (or no
    // tenant context) the FIRST insert is already refused by RLS.
    // T-0249 S2 (0089): the company's own areas.
    TenantTable {
        name: "public.areas",
        insert: with_params!(
            "INSERT INTO areas (tenant_id, code, name_ar, name_en, country) \
             SELECT tenant_id, 'qa_' || tag, 'منطقة', marker, 'SAU' FROM p"
        ),
    },
    // T-0249 S1 (0086): the company's own business units and grades.
    TenantTable {
        name: "public.business_units",
        insert: with_params!(
            "INSERT INTO business_units (tenant_id, code, name_ar, name_en) \
             SELECT tenant_id, 'qa_' || tag, 'وحدة عمل', marker FROM p"
        ),
    },
    TenantTable {
        name: "public.grades",
        insert: with_params!(
            "INSERT INTO grades (tenant_id, code, name_ar, name_en, sort_order) \
             SELECT tenant_id, 'qa_' || tag, 'درجة', marker, 1 FROM p"
        ),
    },
    TenantTable {
        name: "public.contracts",
        insert: with_params!(
            employee_cte!(),
            " INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, weekly_hours, basic_salary) \
             SELECT tenant_id, id, 'INDEFINITE', DATE '2026-01-01', 48, 100000 FROM e"
        ),
    },
    // T-0211 S1 (0094): a probation end of its own contract, with the opinion heard (marker in the note).
    TenantTable {
        name: "public.contract_reviews",
        insert: with_params!(
            employee_cte!(),
            ", c AS (INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, probation_end_date, \
                 weekly_hours, basic_salary) \
                 SELECT tenant_id, id, 'INDEFINITE', DATE '2026-01-01', DATE '2026-03-31', 48, 100000 FROM e \
                 RETURNING tenant_id, employee_id, id) \
             INSERT INTO contract_reviews (tenant_id, employee_id, contract_id, subject, stage, due_date, opinion, \
                 opinion_note, opinion_at) \
             SELECT c.tenant_id, c.employee_id, c.id, 'PROBATION_END', 0, DATE '2026-03-31', 'CONFIRM', \
                 left(p.marker, 500), now() FROM c, p"
        ),
    },
    // T-0278 S0 (0125): a salary change of its own contract (marker in the reason).
    TenantTable {
        name: "public.contract_pay_changes",
        insert: with_params!(
            employee_cte!(),
            ", c AS (INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, weekly_hours, basic_salary) \
                 SELECT tenant_id, id, 'INDEFINITE', DATE '2026-01-01', 48, 100000 FROM e \
                 RETURNING tenant_id, employee_id, id), \
              h AS (INSERT INTO employment_events (tenant_id, employee_id, event_type, effective_date) \
                 SELECT tenant_id, id, 'SALARY_CHANGE', DATE '2026-02-01' FROM e RETURNING id) \
             INSERT INTO contract_pay_changes (tenant_id, contract_id, change_no, effective_from, basic_salary, \
                 housing_allowance, other_allowances, reason, history_event_id, created_by_membership_id) \
             SELECT c.tenant_id, c.id, 1, DATE '2026-02-01', 110000, 0, 0, left(p.marker, 300), h.id, p.membership_id \
             FROM c, h, p"
        ),
    },
    TenantTable {
        name: "public.demo_notes",
        insert: with_params!(
            "INSERT INTO demo_notes (tenant_id, author_membership_id, body) SELECT tenant_id, membership_id, marker FROM p"
        ),
    },
    TenantTable {
        name: "public.employees",
        insert: with_params!(employee_cte!(), " SELECT id FROM e"),
    },
    // T-0200 employee file.
    TenantTable {
        name: "public.employee_dependants",
        insert: with_params!(
            employee_cte!(),
            " INSERT INTO employee_dependants (tenant_id, employee_id, relationship, purposes) \
             SELECT tenant_id, id, 'SON', '{MEDICAL_INSURANCE}' FROM e"
        ),
    },
    // T-0210: a half-entered person (nothing of him is in clear).
    TenantTable {
        name: "public.employee_drafts",
        insert: with_params!(
            "INSERT INTO employee_drafts (tenant_id, created_by_membership_id) SELECT tenant_id, membership_id FROM p"
        ),
    },
    TenantTable {
        name: "public.employee_emergency_contacts",
        insert: with_params!(
            employee_cte!(),
            " INSERT INTO employee_emergency_contacts (tenant_id, employee_id, call_order, relationship) \
             SELECT tenant_id, id, 1, 'SIBLING' FROM e"
        ),
    },
    // T-0238 (0069): a company's own employee field, and a value of one (the field in the same statement).
    TenantTable {
        name: "public.employee_field_definitions",
        insert: with_params!(
            "INSERT INTO employee_field_definitions (tenant_id, field_type, category, label_ar, label_en, position) \
             SELECT tenant_id, 'TEXT', 'JOB', left('حقل ' || tag, 100), left(marker || ' ' || tag, 100), 1 FROM p"
        ),
    },
    TenantTable {
        name: "public.employee_field_values",
        insert: with_params!(
            employee_cte!(),
            ", d AS (INSERT INTO employee_field_definitions (tenant_id, field_type, category, label_ar, label_en, \
                 position) SELECT tenant_id, 'YES_NO', 'PERSONAL', left('قيمة ' || tag, 100), \
                 left('Value ' || marker || ' ' || tag, 100), 1 FROM p RETURNING tenant_id, id) \
             INSERT INTO employee_field_values (tenant_id, employee_id, field_id, value) \
             SELECT e.tenant_id, e.id, d.id, 'true'::jsonb FROM e, d"
        ),
    },
    // T-0239 (0070): a saved view of the employee list, owned by the fixture member.
    TenantTable {
        name: "public.employee_list_views",
        insert: with_params!(
            "INSERT INTO employee_list_views (tenant_id, owner_membership_id, name, columns, filters) \
             SELECT tenant_id, membership_id, left('View ' || marker || ' ' || tag, 100), '{NAME_AR}', '{}'::jsonb FROM p"
        ),
    },
    TenantTable {
        name: "public.employee_private_details",
        insert: with_params!(
            employee_cte!(),
            " INSERT INTO employee_private_details (tenant_id, employee_id) SELECT tenant_id, id FROM e"
        ),
    },
    TenantTable {
        name: "public.employee_qualifications",
        insert: with_params!(
            employee_cte!(),
            " INSERT INTO employee_qualifications (tenant_id, employee_id, level, subject) \
             SELECT e.tenant_id, e.id, 'BACHELOR', p.marker FROM e, p"
        ),
    },
    TenantTable {
        name: "public.employment_changes",
        insert: with_params!(
            employee_cte!(),
            " INSERT INTO employment_changes (tenant_id, employee_id, effective_date, reason, fields, \
             requested_by_membership_id) \
             SELECT e.tenant_id, e.id, DATE '2027-01-01', p.marker, '{MANAGER}', p.membership_id FROM e, p"
        ),
    },
    TenantTable {
        name: "public.work_locations",
        insert: with_params!(
            "INSERT INTO work_locations (tenant_id, code, name_ar, name_en) SELECT tenant_id, 'qa_' || tag, 'موقع', marker FROM p"
        ),
    },
    TenantTable {
        name: "public.employment_events",
        insert: with_params!(
            employee_cte!(),
            " INSERT INTO employment_events (tenant_id, employee_id, event_type, effective_date) \
             SELECT tenant_id, id, 'HIRE', DATE '2026-01-01' FROM e"
        ),
    },
    TenantTable {
        name: "public.feature_flags",
        insert: with_params!(
            "INSERT INTO feature_flags (tenant_id, key, enabled) SELECT tenant_id, 'qa.' || tag, true FROM p"
        ),
    },
    TenantTable {
        name: "public.identity_documents",
        insert: with_params!(
            employee_cte!(),
            " INSERT INTO identity_documents (tenant_id, employee_id, document_type, expiry_date) \
             SELECT tenant_id, id, 'PASSPORT', DATE '2027-01-01' FROM e"
        ),
    },
    TenantTable {
        name: "public.jobs",
        insert: with_params!(
            "INSERT INTO jobs (tenant_id, kind, payload) SELECT tenant_id, 'demo.echo', jsonb_build_object('marker', marker) FROM p"
        ),
    },
    // T-0110: an external write needs a job of the same tenant that runs at most once (composite FK
    // + insert trigger): the fixture creates that job first.
    TenantTable {
        name: "public.job_external_actions",
        insert: with_params!(
            ", j AS (INSERT INTO jobs (tenant_id, kind, payload, max_attempts) \
                    SELECT tenant_id, 'demo.echo', jsonb_build_object('marker', marker), 1 FROM p \
                    RETURNING tenant_id, id) \
             INSERT INTO job_external_actions (tenant_id, action_request_id, attempt, job_id) \
             SELECT tenant_id, gen_random_uuid(), 1, id FROM j"
        ),
    },
    // T-0110: `next_job_id` stays NULL (its composite FK is covered by an FkProbe).
    TenantTable {
        name: "public.job_schedules",
        insert: with_params!(
            "INSERT INTO job_schedules (tenant_id, name, kind, payload, cron) \
             SELECT tenant_id, 'qa.' || tag, 'demo.echo', jsonb_build_object('marker', marker), '0 3 * * *' FROM p"
        ),
    },
    // T-0118 leave tables: parents created in the same statement (employee via `employee_cte!`, a
    // type next to it), so with B's id the FIRST insert is already refused by RLS.
    TenantTable {
        name: "public.leave_balances",
        insert: with_params!(
            employee_cte!(),
            " INSERT INTO leave_balances (tenant_id, employee_id, leave_type_code, adjustment_x100) \
             SELECT tenant_id, id, 'annual', 100 FROM e"
        ),
    },
    // T-0252 S1 (0081): an entitlement, and a new employee holding it (both in the same statement).
    TenantTable {
        name: "public.leave_entitlements",
        insert: with_params!(
            "INSERT INTO leave_entitlements (tenant_id, name_ar, name_en, days_per_year) \
             SELECT tenant_id, 'استحقاق', left(marker || ' ' || tag, 100), 21 FROM p"
        ),
    },
    TenantTable {
        name: "public.leave_employee_entitlements",
        insert: with_params!(
            employee_cte!(),
            ", x AS (INSERT INTO leave_entitlements (tenant_id, name_ar, name_en, days_per_year) \
                 SELECT tenant_id, 'استحقاق', left(marker || ' ' || tag, 100), 21 FROM p RETURNING tenant_id, id) \
             INSERT INTO leave_employee_entitlements (tenant_id, employee_id, entitlement_id, effective_from, \
             days_per_year, source) SELECT e.tenant_id, e.id, x.id, DATE '2026-01-01', 21, 'ASSIGNED' FROM e, x"
        ),
    },
    // T-0252 S3 (0082): a new employee's own leave year, and a year-end line of another new employee.
    TenantTable {
        name: "public.leave_employee_balance_years",
        insert: with_params!(
            employee_cte!(),
            " INSERT INTO leave_employee_balance_years (tenant_id, employee_id, balance_year, start_month, start_day) \
             SELECT e.tenant_id, e.id, 'CUSTOM', 4, 1 FROM e"
        ),
    },
    // 0085 (d681-1): a correction names a written line, so the new employee gets one first.
    TenantTable {
        name: "public.leave_year_end_corrections",
        insert: with_params!(
            employee_cte!(),
            ", y AS (INSERT INTO leave_year_end_lines (tenant_id, employee_id, leave_type_code, year_end, held_x100, \
             kept_x100, lapsed_x100, rule) SELECT e.tenant_id, e.id, 'annual', DATE '2027-01-01', 0, 0, 0, 'RESET' FROM e \
             RETURNING tenant_id, employee_id) \
             INSERT INTO leave_year_end_corrections (tenant_id, employee_id, leave_type_code, year_end, lapsed_x100, \
             reason, corrected_by_membership_id) \
             SELECT y.tenant_id, y.employee_id, 'annual', DATE '2027-01-01', 0, marker, p.membership_id FROM y, p"
        ),
    },
    TenantTable {
        name: "public.leave_year_end_lines",
        insert: with_params!(
            employee_cte!(),
            " INSERT INTO leave_year_end_lines (tenant_id, employee_id, leave_type_code, year_end, held_x100, \
             kept_x100, lapsed_x100, rule, cap_days) \
             SELECT e.tenant_id, e.id, 'annual', DATE '2027-01-01', 4000, 3000, 1000, 'CARRY_UP_TO', 30 FROM e"
        ),
    },
    TenantTable {
        name: "public.leave_holidays",
        insert: with_params!(
            "INSERT INTO leave_holidays (tenant_id, holiday_date, code, name_ar, name_en) \
             SELECT tenant_id, DATE '2030-01-01' + ",
            tag_number!(),
            ", 'QA', \
                    'عطلة', marker FROM p"
        ),
    },
    // T-0153: a new leave with its approval request, and the change of it.
    TenantTable {
        name: "public.leave_changes",
        insert: with_params!(
            employee_cte!(),
            ", t AS (INSERT INTO leave_types (tenant_id, code, effective_from, name_ar, name_en, balance_rule, day_count) \
                    SELECT tenant_id, 'qa_' || left(tag, 20), DATE '2026-01-01', 'نوع', marker, 'NONE', 'CALENDAR' FROM p \
                    RETURNING tenant_id, id, code), \
             r AS (INSERT INTO leave_requests (tenant_id, employee_id, leave_type_id, leave_type_code, start_date, \
                    end_date, days, pay_breakdown, status, decided_at) \
                    SELECT e.tenant_id, e.id, t.id, t.code, DATE '2026-02-01', DATE '2026-02-02', 2, '[]', 'APPROVED', now() \
                    FROM e, t RETURNING tenant_id, id, employee_id), \
             q AS (INSERT INTO approval_request_types (tenant_id, code, name_ar, name_en) \
                    SELECT tenant_id, 'qa_lc_' || tag, 'نوع', marker FROM p RETURNING tenant_id, id), \
             a AS (INSERT INTO approval_requests (tenant_id, request_type_id, requester_membership_id, subject_ref, \
                    chain_id, chain_version, steps, current_step, assignee_role_code) \
                    SELECT q.tenant_id, q.id, p.membership_id, p.membership_id, gen_random_uuid(), 1, '[]', 1, 'owner' \
                    FROM q, p RETURNING tenant_id, id) \
             INSERT INTO leave_changes (tenant_id, leave_request_id, employee_id, kind, end_date_before, days_change_x100, \
                    reason, approval_request_id, requested_by_membership_id) \
             SELECT r.tenant_id, r.id, r.employee_id, 'CANCEL', DATE '2026-02-02', -200, 'Synthetic ' || p.marker, a.id, \
                    p.membership_id FROM r, a, p"
        ),
    },
    TenantTable {
        name: "public.leave_requests",
        insert: with_params!(
            employee_cte!(),
            ", t AS (INSERT INTO leave_types (tenant_id, code, effective_from, name_ar, name_en, balance_rule, day_count) \
                    SELECT tenant_id, 'qa_' || left(tag, 20), DATE '2026-01-01', 'نوع', marker, 'NONE', 'CALENDAR' FROM p \
                    RETURNING tenant_id, id, code) \
             INSERT INTO leave_requests (tenant_id, employee_id, leave_type_id, leave_type_code, start_date, end_date, \
                    days, pay_breakdown, note) \
             SELECT e.tenant_id, e.id, t.id, t.code, DATE '2026-02-01', DATE '2026-02-01', 1, '[]', p.marker \
             FROM e, t, p"
        ),
    },
    TenantTable {
        name: "public.leave_types",
        insert: with_params!(
            "INSERT INTO leave_types (tenant_id, code, effective_from, name_ar, name_en, balance_rule, day_count) \
             SELECT tenant_id, 'qa_' || left(tag, 20), DATE '2026-01-01', 'نوع', marker, 'NONE', 'CALENDAR' FROM p"
        ),
    },
    TenantTable {
        name: "public.legal_entities",
        insert: with_params!(
            "INSERT INTO legal_entities (tenant_id, name_ar, name_en) SELECT tenant_id, 'منشأة ' || tag, marker FROM p"
        ),
    },
    // An assignment needs a role of the same tenant (composite FKs): the fixture creates one first.
    TenantTable {
        name: "public.membership_roles",
        insert: with_params!(
            ", r AS (INSERT INTO roles (tenant_id, code, name_ar, name_en) \
                    SELECT tenant_id, 'qa_' || tag, 'دور', marker FROM p RETURNING tenant_id, id, code) \
             INSERT INTO membership_roles (tenant_id, membership_id, role_code, role_id, scope) \
             SELECT r.tenant_id, p.membership_id, r.code, r.id, 'SELF' FROM r, p"
        ),
    },
    // T-0130 notifications: the dedupe key carries `p.tag` (one row per call).
    TenantTable {
        name: "public.notifications",
        insert: with_params!(
            "INSERT INTO notifications (tenant_id, recipient_membership_id, kind, entity_type, entity_id, dedupe_key) \
             SELECT tenant_id, membership_id, 'LETTER_READY', 'HR_LETTER', gen_random_uuid(), 'qa:' || tag FROM p"
        ),
    },
    TenantTable {
        name: "public.org_units",
        insert: with_params!(
            "INSERT INTO org_units (tenant_id, code, name_ar, name_en) SELECT tenant_id, 'qa_' || tag, 'وحدة', marker FROM p"
        ),
    },
    // T-0110.
    TenantTable {
        name: "public.outbox_events",
        insert: with_params!(
            "INSERT INTO outbox_events (tenant_id, event_type, payload) \
             SELECT tenant_id, 'qa.isolation.created', jsonb_build_object('marker', marker) FROM p"
        ),
    },
    TenantTable {
        name: "public.positions",
        insert: with_params!(
            "INSERT INTO positions (tenant_id, title_ar, title_en) SELECT tenant_id, 'وظيفة', marker FROM p"
        ),
    },
    TenantTable {
        name: "public.role_permissions",
        insert: with_params!(
            ", r AS (INSERT INTO roles (tenant_id, code, name_ar, name_en) \
                    SELECT tenant_id, 'qa_' || tag, 'دور', marker FROM p RETURNING tenant_id, id) \
             INSERT INTO role_permissions (tenant_id, role_id, permission_code) \
             SELECT tenant_id, id, 'qa.isolation.read' FROM r"
        ),
    },
    TenantTable {
        name: "public.roles",
        insert: with_params!(
            "INSERT INTO roles (tenant_id, code, name_ar, name_en) SELECT tenant_id, 'qa_' || tag, 'دور', marker FROM p"
        ),
    },
    // T-0109: one active key per (tenant, purpose) → demote the active one first (a rotation), then
    // insert the next version. Reading `d` in the INSERT forces the UPDATE to finish first (sibling
    // CTE statements have no defined order otherwise). With B's id the UPDATE sees nothing (RLS) and
    // WITH CHECK refuses the INSERT.
    TenantTable {
        name: "public.tenant_data_keys",
        insert: with_params!(
            ", d AS (UPDATE tenant_data_keys k SET status = 'decrypt_only' FROM p \
                    WHERE k.tenant_id = p.tenant_id AND k.purpose = 'field_enc' AND k.status = 'active' RETURNING k.version) \
             INSERT INTO tenant_data_keys (tenant_id, purpose, version, status, kek_id, wrapped_key) \
             SELECT p.tenant_id, 'field_enc', \
                    1 + coalesce((SELECT max(k.version) FROM tenant_data_keys k WHERE k.tenant_id = p.tenant_id), 0), \
                    'active', coalesce((SELECT k.kek_ref FROM tenant_keks k WHERE k.tenant_id = p.tenant_id), 'qa-' || p.tag), \
                    sha512(convert_to(p.marker, 'UTF8')) FROM p \
             WHERE (SELECT count(*) FROM d) >= 0"
        ),
    },
    // T-0109: written only through the secrets_* doors (no runtime INSERT: the own-tenant control
    // expects 42501). One row per tenant, seeded by the owner.
    TenantTable {
        name: "public.tenant_keks",
        insert: with_params!(
            "INSERT INTO tenant_keks (tenant_id, kek_ref) SELECT tenant_id, 'qa-kek/' || tag FROM p"
        ),
    },
    // T-0109: one active version per (tenant, name) → the name carries `p.tag`.
    TenantTable {
        name: "public.tenant_secrets",
        insert: with_params!(
            "INSERT INTO tenant_secrets (tenant_id, name, version, status, ciphertext) \
             SELECT tenant_id, 'qa.' || tag, 1, 'active', sha512(convert_to(marker, 'UTF8')) FROM p"
        ),
    },
    TenantTable {
        name: "public.tenant_settings",
        insert: with_params!(
            "INSERT INTO tenant_settings (tenant_id, key, value_type, value) \
             SELECT tenant_id, 'qa.' || tag, 'string', to_jsonb(marker) FROM p"
        ),
    },
    // T-0120 attendance tables: parents created in the same statement (employee via `employee_cte!`,
    // a shift next to it), so with B's id the FIRST insert is already refused by RLS.
    TenantTable {
        name: "public.time_corrections",
        insert: with_params!(
            employee_cte!(),
            " INSERT INTO time_corrections (tenant_id, employee_id, work_date, check_in_at, reason) \
             SELECT e.tenant_id, e.id, DATE '2026-02-01', TIMESTAMPTZ '2026-02-01 05:00Z', p.marker FROM e, p"
        ),
    },
    TenantTable {
        name: "public.time_punches",
        insert: with_params!(
            employee_cte!(),
            " INSERT INTO time_punches (tenant_id, employee_id, punched_at, direction, source) \
             SELECT tenant_id, id, TIMESTAMPTZ '2026-02-01 05:00Z', 'IN', 'MANUAL' FROM e"
        ),
    },
    // T-0207 (0051): hours away inside a work day.
    TenantTable {
        name: "public.time_short_absences",
        insert: with_params!(
            employee_cte!(),
            " INSERT INTO time_short_absences (tenant_id, employee_id, work_date, starts_at, ends_at, minutes, \
             month_minutes, reason) \
             SELECT e.tenant_id, e.id, DATE '2026-02-01', TIMESTAMPTZ '2026-02-01 05:00Z', \
             TIMESTAMPTZ '2026-02-01 06:00Z', 60, 60, p.marker FROM e, p"
        ),
    },
    // T-0207 slice 2 (0064): overtime asked for on one day.
    TenantTable {
        name: "public.time_overtime_requests",
        insert: with_params!(
            employee_cte!(),
            " INSERT INTO time_overtime_requests (tenant_id, employee_id, work_date, minutes, reason) \
             SELECT e.tenant_id, e.id, DATE '2026-02-01', 60, p.marker FROM e, p"
        ),
    },
    // T-0237 (0066): an attendance policy, and whom one covers (policy and employee in the same statement).
    // The position is the next free one of the tenant and kind, so a second insert of the same tenant never collides
    // with the first (a position from a hash of the tag collided at random: time_policies_position_unique).
    TenantTable {
        name: "public.time_policies",
        insert: with_params!(
            "INSERT INTO time_policies (tenant_id, kind, name, position, applies_to_all, rules) \
             SELECT tenant_id, 'EXCUSE', left(marker || ' ' || tag, 100), \
             (SELECT coalesce(max(q.position), 0) + 1 FROM time_policies q WHERE q.tenant_id = p.tenant_id AND q.kind = 'EXCUSE'), \
             true, '{}'::jsonb FROM p"
        ),
    },
    TenantTable {
        name: "public.time_policy_targets",
        insert: with_params!(
            employee_cte!(),
            ", pol AS (INSERT INTO time_policies (tenant_id, kind, name, position, applies_to_all, rules) \
                 SELECT e.tenant_id, 'PUNCH_CORRECTION', left(p.marker || ' ' || p.tag, 100), \
                 (SELECT coalesce(max(q.position), 0) + 1 FROM time_policies q WHERE q.tenant_id = e.tenant_id AND q.kind = 'PUNCH_CORRECTION'), false, '{}'::jsonb FROM e, p \
                 RETURNING tenant_id, id) \
             INSERT INTO time_policy_targets (tenant_id, policy_id, employee_id) \
             SELECT pol.tenant_id, pol.id, e.id FROM pol, e"
        ),
    },
    // T-0242 (0072): the kept position of a punch, a location group and one of its places (group and location in
    // the same statement), and an employee's own location policy (policy and employee in the same statement).
    TenantTable {
        name: "public.time_punch_positions",
        insert: with_params!(
            employee_cte!(),
            ", pu AS (INSERT INTO time_punches (tenant_id, employee_id, punched_at, direction, source, location_verdict, \
                 flags) SELECT tenant_id, id, TIMESTAMPTZ '2026-02-01 05:00Z', 'IN', 'SELF_WEB', 'OUTSIDE', \
                 '{OUTSIDE_FENCE}' FROM e RETURNING tenant_id, id) \
             INSERT INTO time_punch_positions (tenant_id, punch_id, latitude, longitude, purge_after) \
             SELECT tenant_id, id, 24.7136, 46.6753, DATE '2026-08-01' FROM pu"
        ),
    },
    // T-0255 S1 (0117): a punch outside every window that HR accepted for a work day (punch in the same statement).
    TenantTable {
        name: "public.time_punch_acceptances",
        insert: with_params!(
            employee_cte!(),
            ", pu AS (INSERT INTO time_punches (tenant_id, employee_id, punched_at, direction, source) \
                 SELECT tenant_id, id, TIMESTAMPTZ '2026-02-01 23:30Z', 'OUT', 'MANUAL' FROM e RETURNING tenant_id, id) \
             INSERT INTO time_punch_acceptances (tenant_id, punch_id, work_date, accepted_by_membership_id) \
             SELECT pu.tenant_id, pu.id, DATE '2026-02-01', p.membership_id FROM pu, p"
        ),
    },
    // T-0264 S1 (0090): the company's new-hire form (code from the tag: one per company), its papers, a pre-hire
    // space (no draft: the live-draft key cannot fire) and a paper of a space made in the same statement.
    TenantTable {
        name: "public.prehire_form_fields",
        insert: with_params!(
            "INSERT INTO prehire_form_fields (tenant_id, code, required) SELECT tenant_id, 'qa_' || tag, true FROM p"
        ),
    },
    TenantTable {
        name: "public.prehire_paper_types",
        insert: with_params!(
            "INSERT INTO prehire_paper_types (tenant_id, name_ar, name_en, required, sort_order) \
             SELECT tenant_id, 'ورقة', marker, true, 1 FROM p"
        ),
    },
    TenantTable {
        name: "public.prehire_spaces",
        insert: with_params!(
            "INSERT INTO prehire_spaces (tenant_id, sections, created_by_membership_id) \
             SELECT tenant_id, '{PERSONAL}', membership_id FROM p"
        ),
    },
    TenantTable {
        name: "public.prehire_space_papers",
        insert: with_params!(
            ", s AS (INSERT INTO prehire_spaces (tenant_id, sections, created_by_membership_id) \
                     SELECT tenant_id, '{PAPERS}', membership_id FROM p RETURNING tenant_id, id) \
             INSERT INTO prehire_space_papers (tenant_id, space_id, name_ar, name_en, required, sort_order) \
             SELECT s.tenant_id, s.id, 'ورقة', p.marker, true, 1 FROM s, p"
        ),
    },
    // T-0242 S4 (0078): a notice acknowledgement and a manual legal hold of a new employee.
    TenantTable {
        name: "public.privacy_notice_acks",
        insert: with_params!(
            employee_cte!(),
            " INSERT INTO privacy_notice_acks (tenant_id, employee_id, notice_key, text_version, channel, shown_at) \
             SELECT e.tenant_id, e.id, 'time.self_punch', md5(p.tag), 'WEB', now() FROM e, p"
        ),
    },
    TenantTable {
        name: "public.privacy_legal_holds",
        insert: with_params!(
            employee_cte!(),
            " INSERT INTO privacy_legal_holds (tenant_id, employee_id, source, reason, placed_by_membership_id) \
             SELECT e.tenant_id, e.id, 'MANUAL', p.marker, p.membership_id FROM e, p"
        ),
    },
    // T-0242 S3 (0080): a phone bound by itself to a new employee (key hash from the tag).
    TenantTable {
        name: "public.time_devices",
        insert: with_params!(
            employee_cte!(),
            " INSERT INTO time_devices (tenant_id, employee_id, key_hash, status, origin, bound_at) \
             SELECT e.tenant_id, e.id, sha256(convert_to(p.tag, 'UTF8')), 'ACTIVE', 'FIRST_BIND', now() FROM e, p"
        ),
    },
    TenantTable {
        name: "public.time_punch_location_groups",
        insert: with_params!(
            "INSERT INTO time_punch_location_groups (tenant_id, name_ar, name_en) \
             SELECT tenant_id, left('م ' || tag, 100), left(marker || ' ' || tag, 100) FROM p"
        ),
    },
    TenantTable {
        name: "public.time_punch_location_group_items",
        insert: with_params!(
            ", g AS (INSERT INTO time_punch_location_groups (tenant_id, name_ar, name_en) \
                 SELECT tenant_id, left('ق ' || tag, 100), left('Items ' || marker || ' ' || tag, 100) FROM p \
                 RETURNING tenant_id, id), \
             l AS (INSERT INTO work_locations (tenant_id, code, name_ar, name_en) \
                 SELECT tenant_id, 'qg_' || tag, 'موقع', marker FROM p RETURNING tenant_id, id) \
             INSERT INTO time_punch_location_group_items (tenant_id, group_id, work_location_id, side) \
             SELECT g.tenant_id, g.id, l.id, 'BOTH' FROM g, l"
        ),
    },
    TenantTable {
        name: "public.time_punch_policy_overrides",
        insert: with_params!(
            employee_cte!(),
            ", pol AS (INSERT INTO time_policies (tenant_id, kind, name, position, applies_to_all, rules) \
                 SELECT e.tenant_id, 'PUNCH_LOCATION', left(p.marker || ' ' || p.tag, 100), \
                 (SELECT coalesce(max(q.position), 0) + 1 FROM time_policies q WHERE q.tenant_id = e.tenant_id AND q.kind = 'PUNCH_LOCATION'), true, \
                 '{\"mode\": \"BLOCKED\", \"channels\": []}'::jsonb FROM e, p RETURNING tenant_id, id) \
             INSERT INTO time_punch_policy_overrides (tenant_id, employee_id, policy_id, set_by_membership_id) \
             SELECT pol.tenant_id, e.id, pol.id, p.membership_id FROM pol, e, p"
        ),
    },
    // T-0265 S1b: the punch reminders an employee muted for himself.
    TenantTable {
        name: "public.time_punch_reminder_mutes",
        insert: with_params!(
            employee_cte!(),
            " INSERT INTO time_punch_reminder_mutes (tenant_id, employee_id, before_start) \
             SELECT e.tenant_id, e.id, true FROM e"
        ),
    },
    // T-0172: an employee group, and a person named in one (group and employee in the same statement).
    TenantTable {
        name: "public.employee_groups",
        insert: with_params!(
            "INSERT INTO employee_groups (tenant_id, name_ar, name_en, kind) \
             SELECT tenant_id, left('م ' || tag, 200), left(marker || ' ' || tag, 200), 'DYNAMIC' FROM p"
        ),
    },
    TenantTable {
        name: "public.employee_group_people",
        insert: with_params!(
            employee_cte!(),
            ", g AS (INSERT INTO employee_groups (tenant_id, name_ar, name_en, kind) \
                 SELECT p.tenant_id, left('ق ' || p.tag, 200), left('List ' || p.marker || ' ' || p.tag, 200), \
                 'STATIC' FROM p RETURNING tenant_id, id) \
             INSERT INTO employee_group_people (tenant_id, group_id, employee_id, mode) \
             SELECT g.tenant_id, g.id, e.id, 'INCLUDE' FROM g, e"
        ),
    },
    // T-0240: an extra manager of a group (group and employee in the same statement).
    TenantTable {
        name: "public.employee_group_managers",
        insert: with_params!(
            employee_cte!(),
            ", g AS (INSERT INTO employee_groups (tenant_id, name_ar, name_en, kind) \
                 SELECT p.tenant_id, left('د ' || p.tag, 200), left('Managed ' || p.marker || ' ' || p.tag, 200), \
                 'STATIC' FROM p RETURNING tenant_id, id) \
             INSERT INTO employee_group_managers (tenant_id, group_id, employee_id) \
             SELECT g.tenant_id, g.id, e.id FROM g, e"
        ),
    },
    // T-0149 attendance month: the sheet, its version and the employee are created in the same statement. A
    // difference needs a confirmed version: it points at the tenant's own one (seed_tenant).
    TenantTable {
        name: "public.time_sheet_days",
        insert: with_params!(
            sheet_version_cte!(),
            " INSERT INTO time_sheet_days (tenant_id, version_id, employee_id, work_date, status) \
             SELECT v.tenant_id, v.id, e.id, DATE '2026-02-01', 'PRESENT' FROM v, e"
        ),
    },
    TenantTable {
        name: "public.time_sheet_decisions",
        insert: with_params!(
            sheet_cte!(),
            " INSERT INTO time_sheet_decisions (tenant_id, sheet_id, employee_id, work_date, item, decision, facts, \
             reason, decided_by_membership_id) \
             SELECT s.tenant_id, s.id, e.id, DATE '2026-02-01', 'ABSENCE', 'EXCUSED', '{}', p.marker, p.membership_id \
             FROM s, e, p"
        ),
    },
    TenantTable {
        name: "public.time_sheet_differences",
        insert: with_params!(
            employee_cte!(),
            " INSERT INTO time_sheet_differences (tenant_id, version_id, employee_id, work_date, cause, day_after) \
             SELECT e.tenant_id, \
                    (SELECT current_version_id FROM time_sheets WHERE current_version_id IS NOT NULL LIMIT 1), \
                    e.id, DATE '2026-02-01', 'PUNCH', jsonb_build_object('marker', p.marker) FROM e, p"
        ),
    },
    TenantTable {
        name: "public.time_sheet_events",
        insert: with_params!(
            sheet_cte!(),
            " INSERT INTO time_sheet_events (tenant_id, sheet_id, kind, actor_membership_id) \
             SELECT s.tenant_id, s.id, 'TEAM_REVIEWED', p.membership_id FROM s, p"
        ),
    },
    TenantTable {
        name: "public.time_sheet_exclusions",
        insert: with_params!(
            sheet_cte!(),
            " INSERT INTO time_sheet_exclusions (tenant_id, sheet_id, employee_id, reason, excluded_by_membership_id) \
             SELECT s.tenant_id, s.id, e.id, p.marker, p.membership_id FROM s, e, p"
        ),
    },
    TenantTable {
        name: "public.time_sheet_opinions",
        insert: with_params!(
            sheet_cte!(),
            " INSERT INTO time_sheet_opinions (tenant_id, sheet_id, employee_id, work_date, item, opinion, note, \
             given_by_membership_id) \
             SELECT s.tenant_id, s.id, e.id, DATE '2026-02-01', 'ABSENCE', 'DID_NOT_ATTEND', p.marker, \
             p.membership_id FROM s, e, p"
        ),
    },
    // T-0256 S1 (0084): a day of a new open sheet marked ready for payroll.
    TenantTable {
        name: "public.time_sheet_ready_days",
        insert: with_params!(
            sheet_cte!(),
            " INSERT INTO time_sheet_ready_days (tenant_id, sheet_id, work_date, marked_by_membership_id) \
             SELECT s.tenant_id, s.id, DATE '2026-02-02', p.membership_id FROM s, p"
        ),
    },
    // T-0288 S2 (0163): the days of a person on a version that is not confirmed yet.
    TenantTable {
        name: "public.time_sheet_people",
        insert: with_params!(
            sheet_version_cte!(),
            " INSERT INTO time_sheet_people (tenant_id, version_id, employee_id, first_day, last_day) \
             SELECT v.tenant_id, v.id, e.id, DATE '2026-02-02', DATE '2026-02-28' FROM v, e"
        ),
    },
    // T-0288 S2d (0172): somebody paid before the version in force was confirmed.
    TenantTable {
        name: "public.time_sheet_unpaid_people",
        insert: with_params!(
            employee_cte!(),
            " INSERT INTO time_sheet_unpaid_people (tenant_id, version_id, employee_id) \
             SELECT e.tenant_id, \
                    (SELECT current_version_id FROM time_sheets WHERE current_version_id IS NOT NULL LIMIT 1), e.id FROM e"
        ),
    },
    TenantTable {
        name: "public.time_sheet_versions",
        insert: with_params!(
            sheet_cte!(),
            " INSERT INTO time_sheet_versions (tenant_id, sheet_id, version_no, closed_through, policy, \
             confirmed_by_membership_id) \
             SELECT s.tenant_id, s.id, 1, DATE '2026-02-28', jsonb_build_object('marker', p.marker), p.membership_id \
             FROM s, p"
        ),
    },
    TenantTable {
        name: "public.time_sheets",
        insert: with_params!(
            employee_cte!(),
            " INSERT INTO time_sheets (tenant_id, legal_entity_id, month) \
             SELECT tenant_id, id, DATE '2026-02-01' FROM l"
        ),
    },
    TenantTable {
        name: "public.time_shift_assignments",
        insert: with_params!(
            employee_cte!(),
            ", s AS (INSERT INTO time_shifts (tenant_id, code, name_ar, name_en, start_time, end_time, work_days) \
                    SELECT tenant_id, 'QA_' || upper(left(md5(tag), 20)), 'وردية', marker, TIME '08:00', TIME '17:00', \
                    '{1}' FROM p RETURNING tenant_id, id) \
             INSERT INTO time_shift_assignments (tenant_id, shift_id, employee_id, effective_from) \
             SELECT s.tenant_id, s.id, e.id, DATE '2026-01-01' FROM s, e"
        ),
    },
    // T-0144: a pattern period (its pattern created in the same statement) and a special case.
    TenantTable {
        name: "public.time_shift_periods",
        insert: with_params!(
            ", s AS (INSERT INTO time_shifts (tenant_id, code, name_ar, name_en, start_time, end_time, work_days) \
                    SELECT tenant_id, 'QP_' || upper(left(md5(tag), 20)), 'وردية', marker, TIME '08:00', TIME '17:00', \
                    '{1}' FROM p RETURNING tenant_id, id) \
             INSERT INTO time_shift_periods (tenant_id, shift_id, weekday, seq, start_time, end_time, ends_next_day) \
             SELECT s.tenant_id, s.id, 1, 1, TIME '08:00', TIME '17:00', false FROM s"
        ),
    },
    TenantTable {
        name: "public.time_employee_rules",
        insert: with_params!(
            employee_cte!(),
            " INSERT INTO time_employee_rules (tenant_id, employee_id, punch_exempt, ramadan_reduced, \
             effective_from, reason_code) SELECT tenant_id, id, true, false, DATE '2026-01-01', 'SENIOR' FROM e"
        ),
    },
    TenantTable {
        name: "public.time_shifts",
        insert: with_params!(
            "INSERT INTO time_shifts (tenant_id, code, name_ar, name_en, start_time, end_time, work_days) \
             SELECT tenant_id, 'QA_' || upper(left(md5(tag), 20)), 'وردية', marker, TIME '08:00', TIME '17:00', \
             '{1}' FROM p"
        ),
    },
    // T-0121 payroll tables: parents created in the same statement (legal entity + employee via
    // `employee_cte!`, a run next to them), so with B's id the FIRST insert is already refused by RLS.
    // T-0180: a remembered entry name (the tag keeps the match key unique per attempt).
    TenantTable {
        name: "public.payroll_entry_names",
        insert: with_params!(
            "INSERT INTO payroll_entry_names (tenant_id, kind, name_ar, match_key) \
             SELECT tenant_id, 'DEDUCTION', left(marker, 60), 'qa ' || tag FROM p"
        ),
    },
    // T-0280 S2 (0129): an allowance of the company's list, and a ready type the company switched off.
    TenantTable {
        name: "public.payroll_allowances",
        insert: with_params!(
            "INSERT INTO payroll_allowances (tenant_id, code, name_ar, description) \
             SELECT tenant_id, 'QA_' || upper(left(md5(tag), 12)), left(marker, 100), marker FROM p"
        ),
    },
    TenantTable {
        name: "public.payroll_ready_entry_types",
        insert: with_params!(
            "INSERT INTO payroll_ready_entry_types (tenant_id, kind, code, description, stopped_at) \
             SELECT tenant_id, 'ADDITION', 'QA_' || upper(left(md5(tag), 12)), marker, now() FROM p"
        ),
    },
    // T-0282 (0133): the one ticket policy of the company (upsert: the fixture runs more than once) and a cost.
    TenantTable {
        name: "public.payroll_ticket_policies",
        insert: with_params!(
            " INSERT INTO payroll_ticket_policies (tenant_id, pays, includes_family, max_family_members) \
             SELECT tenant_id, 'YEARLY', true, 1 + length(tag) % 10 FROM p \
             ON CONFLICT (tenant_id) DO UPDATE SET max_family_members = EXCLUDED.max_family_members"
        ),
    },
    TenantTable {
        name: "public.payroll_ticket_costs",
        insert: with_params!(
            " INSERT INTO payroll_ticket_costs (tenant_id, nationality, amount) \
             SELECT tenant_id, 'QAZ', length(marker) FROM p \
             ON CONFLICT (tenant_id, nationality) DO UPDATE SET amount = EXCLUDED.amount"
        ),
    },
    // T-0283 (0136): a trip city and policy; a destination and a new employee, each of a policy of its own.
    TenantTable {
        name: "public.payroll_trip_cities",
        insert: with_params!(
            " INSERT INTO payroll_trip_cities (tenant_id, name, name_key) \
             SELECT tenant_id, left(marker, 100), 'qa ' || tag FROM p"
        ),
    },
    TenantTable {
        name: "public.payroll_trip_policies",
        insert: with_params!(
            " INSERT INTO payroll_trip_policies (tenant_id, name, name_key) \
             SELECT tenant_id, left(marker, 100), 'qa ' || tag FROM p"
        ),
    },
    TenantTable {
        name: "public.payroll_trip_policy_destinations",
        insert: with_params!(
            ", t AS (INSERT INTO payroll_trip_policies (tenant_id, name, name_key) \
                    SELECT tenant_id, left(marker, 100), 'qa dest ' || tag FROM p RETURNING tenant_id, id), \
             c AS (INSERT INTO payroll_trip_cities (tenant_id, name, name_key) \
                    SELECT tenant_id, left(marker, 100), 'qa dest ' || tag FROM p RETURNING id) \
             INSERT INTO payroll_trip_policy_destinations (tenant_id, policy_id, city_id, position, travel_days, \
                    accommodation, transport, food) SELECT t.tenant_id, t.id, c.id, 1, 1, 100, 100, 100 FROM t, c"
        ),
    },
    TenantTable {
        name: "public.payroll_trip_policy_employees",
        insert: with_params!(
            employee_cte!(),
            ", t AS (INSERT INTO payroll_trip_policies (tenant_id, name, name_key) \
                    SELECT tenant_id, left(marker, 100), 'qa emp ' || tag FROM p RETURNING tenant_id, id) \
             INSERT INTO payroll_trip_policy_employees (tenant_id, policy_id, employee_id) \
             SELECT t.tenant_id, t.id, e.id FROM t, e"
        ),
    },
    // T-0270 (0173): a trip, and the days of one of the fixture's trips that has none yet.
    TenantTable {
        name: "public.payroll_trips",
        insert: with_params!(
            employee_cte!(),
            ", c AS (INSERT INTO payroll_trip_cities (tenant_id, name, name_key) \
                    SELECT tenant_id, left(marker, 100), 'qa trip ' || tag FROM p RETURNING id) \
             INSERT INTO payroll_trips (tenant_id, employee_id, city_id, first_day, last_day, purpose, accommodation, transport, \
                    food, requested_by_membership_id) \
             SELECT e.tenant_id, e.id, c.id, DATE '2026-02-01', DATE '2026-02-02', left(p.marker, 300), true, true, true, m.id \
             FROM e, c, p, LATERAL (SELECT id FROM user_memberships WHERE tenant_id = p.tenant_id LIMIT 1) m"
        ),
    },
    // LEFT JOIN: without a tenant no trip is visible; the statement still offers a row, so that the policy of this table has to refuse it.
    TenantTable {
        name: "public.time_trip_days",
        insert: with_params!(
            "INSERT INTO time_trip_days (tenant_id, employee_id, trip_id, first_day, last_day) \
             SELECT p.tenant_id, t.employee_id, t.id, t.first_day, t.last_day FROM p LEFT JOIN LATERAL ( \
                 SELECT t.employee_id, t.id, t.first_day, t.last_day FROM payroll_trips t \
                 WHERE NOT EXISTS (SELECT 1 FROM time_trip_days d WHERE d.trip_id = t.id) ORDER BY t.id LIMIT 1) t ON true"
        ),
    },
    // T-0297 (0175): the tickets of a new employee for a year.
    TenantTable {
        name: "public.payroll_ticket_requests",
        insert: with_params!(
            employee_cte!(),
            " INSERT INTO payroll_ticket_requests (tenant_id, employee_id, year, family_members, requested_by_membership_id) \
             SELECT e.tenant_id, e.id, 2026, 1, m.id \
             FROM e, p, LATERAL (SELECT id FROM user_memberships WHERE tenant_id = p.tenant_id LIMIT 1) m"
        ),
    },
    TenantTable {
        name: "public.payroll_hour_policies",
        insert: with_params!(
            " INSERT INTO payroll_hour_policies (tenant_id, name_ar, name_ar_key, hours) \
             SELECT p.tenant_id, left(p.marker, 100), 'qa ' || p.tag, \
             (SELECT min(h) FROM generate_series(3, 12) h WHERE NOT EXISTS (SELECT 1 FROM payroll_hour_policies o \
             WHERE o.tenant_id = p.tenant_id AND o.hours = h)) FROM p"
        ),
    },
    TenantTable {
        name: "public.payroll_hour_policy_employees",
        insert: with_params!(
            employee_cte!(),
            ", t AS (INSERT INTO payroll_hour_policies (tenant_id, name_ar, name_ar_key, hours) \
                    SELECT p.tenant_id, left(p.marker, 100), 'qa emp ' || p.tag, \
                    (SELECT min(h) FROM generate_series(3, 12) h WHERE NOT EXISTS (SELECT 1 FROM payroll_hour_policies o \
                    WHERE o.tenant_id = p.tenant_id AND o.hours = h)) FROM p \
                    RETURNING tenant_id, id) \
             INSERT INTO payroll_hour_policy_employees (tenant_id, policy_id, employee_id) \
             SELECT t.tenant_id, t.id, e.id FROM t, e"
        ),
    },
    TenantTable {
        name: "public.payroll_gosi_rates",
        insert: with_params!(
            "INSERT INTO payroll_gosi_rates (tenant_id, regime, effective_from, employee_rate_bp, employer_rate_bp, \
             max_wage, note) \
             SELECT tenant_id, 'NON_SAUDI', DATE '2030-01-01' + ",
            tag_number!(),
            ", \
             0, 200, 4500000, marker FROM p"
        ),
    },
    TenantTable {
        name: "public.payroll_pay_components",
        insert: with_params!(
            employee_cte!(),
            " INSERT INTO payroll_pay_components (tenant_id, employee_id, code, name_ar, name_en, amount, effective_from) \
             SELECT e.tenant_id, e.id, 'QA', 'بدل', p.marker, 100, DATE '2026-01-01' FROM e, p"
        ),
    },
    // T-0150: paid from one of the locked months of the fixture tenant.
    TenantTable {
        name: "public.payroll_salary_places",
        insert: with_params!(
            "INSERT INTO payroll_salary_places (tenant_id, run_id, employee_id, amount, state, paid_on, method, \
             reference, note) SELECT p.tenant_id, COALESCE(f.run_id, gen_random_uuid()), \
             COALESCE(f.employee_id, gen_random_uuid()), COALESCE(f.net_amount, 100), 'HANDED_OVER', \
             DATE '2025-06-01', 'BANK_TRANSFER', 'TRX-1', p.marker",
            unpaid_payslip!()
        ),
    },
    // T-0261 (0177): a transfer of one of them, and the salary in it.
    TenantTable {
        name: "public.payroll_transfers",
        insert: with_params!(
            "INSERT INTO payroll_transfers (tenant_id, number, run_id, way, state, recorded_singly, paid_on, paid_at, \
             paid_by_membership_id, reference, created_by_membership_id) SELECT p.tenant_id, \
             1 + abs(hashtext(gen_random_uuid()::text)::bigint), COALESCE(f.run_id, gen_random_uuid()), 'DIRECT', 'PAID', true, \
             DATE '2025-06-01', now(), p.membership_id, p.marker, p.membership_id",
            unpaid_payslip!()
        ),
    },
    TenantTable {
        name: "public.payroll_transfer_people",
        insert: with_params!(
            ", f AS (SELECT f.*",
            unpaid_payslip!(),
            "), t AS (INSERT INTO payroll_transfers (tenant_id, number, run_id, way, state, recorded_singly, \
                    created_by_membership_id) SELECT p.tenant_id, 1 + abs(hashtext(gen_random_uuid()::text)::bigint), \
                    COALESCE(f.run_id, gen_random_uuid()), 'DIRECT', 'PREPARED', true, p.membership_id FROM f, p \
                    RETURNING tenant_id, id) \
             INSERT INTO payroll_transfer_people (tenant_id, transfer_id, run_id, employee_id, payslip_id, amount) \
             SELECT t.tenant_id, t.id, COALESCE(f.run_id, gen_random_uuid()), COALESCE(f.employee_id, gen_random_uuid()), \
             COALESCE(f.id, gen_random_uuid()), COALESCE(f.net_amount, 100) FROM f, t"
        ),
    },
    TenantTable {
        name: "public.payroll_payment_events",
        insert: with_params!(
            ", s AS (INSERT INTO payroll_salary_places (tenant_id, run_id, employee_id, amount, state, paid_on, method, \
                    reference) SELECT p.tenant_id, COALESCE(f.run_id, gen_random_uuid()), \
                    COALESCE(f.employee_id, gen_random_uuid()), COALESCE(f.net_amount, 100), 'HANDED_OVER', \
                    DATE '2025-06-01', 'BANK_TRANSFER', 'TRX-1'",
            unpaid_payslip!(),
            " RETURNING tenant_id, id, run_id, employee_id) \
             INSERT INTO payroll_payment_events (tenant_id, place_id, run_id, employee_id, seq, kind, reason, \
             by_membership_id) SELECT s.tenant_id, s.id, s.run_id, s.employee_id, 1, 'RECORDED', \
             'Synthetic ' || p.marker, p.membership_id FROM s, p"
        ),
    },
    // T-0244 S5 safeguards (0105): a penalty a skipped month of its own run gave back, not closed yet.
    TenantTable {
        name: "public.payroll_skip_items",
        insert: with_params!(
            employee_cte!(),
            ", r AS (INSERT INTO payroll_runs (tenant_id, legal_entity_id, period_start, period_end) \
                    SELECT tenant_id, id, DATE '2026-01-01', DATE '2026-01-31' FROM l RETURNING tenant_id, id) \
             INSERT INTO payroll_skip_items (tenant_id, run_id, skipped_at, kind, item_id, employee_id, amount) \
             SELECT r.tenant_id, r.id, now(), 'PENALTY', gen_random_uuid(), e.id, 100 FROM r, e"
        ),
    },
    // T-0244 S7 (0098): a payslip of its own run left out (NET_ZERO), and a salary held on a court order of an
    // employee of its own (one open hold per employee; marker in the reason).
    TenantTable {
        name: "public.payroll_run_exclusions",
        insert: with_params!(
            employee_cte!(),
            ", r AS (INSERT INTO payroll_runs (tenant_id, legal_entity_id, period_start, period_end) \
                    SELECT tenant_id, id, DATE '2026-01-01', DATE '2026-01-31' FROM l RETURNING tenant_id, id), \
             s AS (INSERT INTO payroll_payslips (tenant_id, run_id, employee_id, employee_code, days_in_period, \
                    employed_days, gross_amount, deduction_amount, net_amount, employer_contribution, lines, facts) \
                    SELECT r.tenant_id, r.id, e.id, 'QA1', 31, 31, 0, 0, 0, 0, '[]', '{}' FROM r, e \
                    RETURNING tenant_id, run_id, employee_id) \
             INSERT INTO payroll_run_exclusions (tenant_id, run_id, employee_id, reason_code) \
             SELECT s.tenant_id, s.run_id, s.employee_id, 'NET_ZERO' FROM s"
        ),
    },
    // T-0250 S1 (0110): a pay group of a new legal entity, and an employee of it placed in a new group.
    TenantTable {
        name: "public.payroll_pay_groups",
        insert: with_params!(
            employee_cte!(),
            " INSERT INTO payroll_pay_groups (tenant_id, legal_entity_id, name_ar) \
             SELECT l.tenant_id, l.id, left('Synthetic ' || p.marker, 100) FROM l, p"
        ),
    },
    TenantTable {
        name: "public.payroll_pay_group_members",
        insert: with_params!(
            employee_cte!(),
            ", g AS (INSERT INTO payroll_pay_groups (tenant_id, legal_entity_id, name_ar) \
                    SELECT l.tenant_id, l.id, left('Synthetic ' || p.marker, 100) FROM l, p \
                    RETURNING tenant_id, legal_entity_id, id) \
             INSERT INTO payroll_pay_group_members (tenant_id, employee_id, legal_entity_id, pay_group_id, from_month) \
             SELECT g.tenant_id, e.id, g.legal_entity_id, g.id, DATE '2030-01-01' FROM g, e"
        ),
    },
    // T-0250 S3 (0127): a payroll manager of a new pay group of a new legal entity.
    TenantTable {
        name: "public.payroll_pay_group_managers",
        insert: with_params!(
            employee_cte!(),
            ", g AS (INSERT INTO payroll_pay_groups (tenant_id, legal_entity_id, name_ar) \
                    SELECT l.tenant_id, l.id, left('Synthetic ' || p.marker, 100) FROM l, p \
                    RETURNING tenant_id, id) \
             INSERT INTO payroll_pay_group_managers (tenant_id, pay_group_id, membership_id, role, \
                    created_by_membership_id) \
             SELECT g.tenant_id, g.id, p.membership_id, 'RUN_VIEWER', p.membership_id FROM g, p"
        ),
    },
    // T-0288 (0154): the last day counted in one month of a new pay group of a new legal entity.
    TenantTable {
        name: "public.payroll_pay_group_windows",
        insert: with_params!(
            employee_cte!(),
            ", g AS (INSERT INTO payroll_pay_groups (tenant_id, legal_entity_id, name_ar) \
                    SELECT l.tenant_id, l.id, left('Synthetic ' || p.marker, 100) FROM l, p \
                    RETURNING tenant_id, id) \
             INSERT INTO payroll_pay_group_windows (tenant_id, pay_group_id, month, ends_on) \
             SELECT g.tenant_id, g.id, DATE '2030-01-01', DATE '2030-01-25' FROM g"
        ),
    },
    // T-0251 S1 (0114): what a new pay group of a new legal entity states about the payroll calculation.
    TenantTable {
        name: "public.payroll_calculation_settings",
        insert: with_params!(
            employee_cte!(),
            ", g AS (INSERT INTO payroll_pay_groups (tenant_id, legal_entity_id, name_ar) \
                    SELECT l.tenant_id, l.id, left('Synthetic ' || p.marker, 100) FROM l, p \
                    RETURNING tenant_id, id) \
             INSERT INTO payroll_calculation_settings (tenant_id, pay_group_id, day_basis) \
             SELECT g.tenant_id, g.id, 'DAYS_30' FROM g"
        ),
    },
    // T-0280 S3a (0131): how a new pay group of a new legal entity works out an allowance.
    TenantTable {
        name: "public.payroll_item_settings",
        insert: with_params!(
            employee_cte!(),
            ", g AS (INSERT INTO payroll_pay_groups (tenant_id, legal_entity_id, name_ar) \
                    SELECT l.tenant_id, l.id, left('Synthetic ' || p.marker, 100) FROM l, p \
                    RETURNING tenant_id, id) \
             INSERT INTO payroll_item_settings (tenant_id, pay_group_id, item_kind, item_code, calculation) \
             SELECT g.tenant_id, g.id, 'ALLOWANCE', 'TRANSPORT', 'FIXED_AMOUNT' FROM g"
        ),
    },
    TenantTable {
        name: "public.payroll_salary_holds",
        insert: with_params!(
            employee_cte!(),
            " INSERT INTO payroll_salary_holds (tenant_id, employee_id, from_month, reason_code, document_reference, \
             share_bp, debt_kind, reason, created_by_membership_id) \
             SELECT e.tenant_id, e.id, DATE '2026-01-01', 'COURT_ORDER', 'SYN-COURT-1', 2500, 'OTHER', \
             left('Synthetic hold ' || p.marker, 300), p.membership_id FROM e, p"
        ),
    },
    TenantTable {
        name: "public.payroll_payslips",
        insert: with_params!(
            employee_cte!(),
            ", r AS (INSERT INTO payroll_runs (tenant_id, legal_entity_id, period_start, period_end) \
                    SELECT tenant_id, id, DATE '2026-01-01', DATE '2026-01-31' FROM l RETURNING tenant_id, id) \
             INSERT INTO payroll_payslips (tenant_id, run_id, employee_id, employee_code, days_in_period, employed_days, \
             gross_amount, deduction_amount, net_amount, employer_contribution, lines, facts) \
             SELECT r.tenant_id, r.id, e.id, 'QA1', 31, 31, 100, 0, 100, 0, '[]', '{}' FROM r, e"
        ),
    },
    // T-0229: a court decision and a consent, each with an employee of its own.
    TenantTable {
        name: "public.payroll_court_decisions",
        insert: with_params!(
            employee_cte!(),
            " INSERT INTO payroll_court_decisions (tenant_id, employee_id, reference, decided_on, share_bp, \
             created_by_membership_id) \
             SELECT e.tenant_id, e.id, p.marker, DATE '2026-01-01', 6000, p.membership_id FROM e, p"
        ),
    },
    TenantTable {
        name: "public.payroll_difference_consents",
        insert: with_params!(
            employee_cte!(),
            " INSERT INTO payroll_difference_consents (tenant_id, employee_id, month, amount, difference_ids, \
             consent_on, created_by_membership_id) \
             SELECT e.tenant_id, e.id, DATE '2026-01-01', -100, ARRAY[e.id], DATE '2026-02-01', p.membership_id \
             FROM e, p"
        ),
    },
    // T-0203: the corrected payslip and its run are created in the same statement.
    TenantTable {
        name: "public.payroll_payslip_corrections",
        insert: with_params!(
            employee_cte!(),
            ", r AS (INSERT INTO payroll_runs (tenant_id, legal_entity_id, period_start, period_end) \
                    SELECT tenant_id, id, DATE '2026-01-01', DATE '2026-01-31' FROM l RETURNING tenant_id, id), \
             s AS (INSERT INTO payroll_payslips (tenant_id, run_id, employee_id, employee_code, days_in_period, \
                    employed_days, gross_amount, deduction_amount, net_amount, employer_contribution, lines, facts) \
                    SELECT r.tenant_id, r.id, e.id, 'QA1', 31, 31, 100, 0, 100, 0, '[]', '{}' FROM r, e \
                    RETURNING tenant_id, run_id, employee_id) \
             INSERT INTO payroll_payslip_corrections (tenant_id, run_id, employee_id, seq, wrong_lines, right_lines, \
             net_difference, employer_difference, reason, created_by_membership_id) \
             SELECT s.tenant_id, s.run_id, s.employee_id, 1, '[]', '[]', 100, 0, 'Synthetic ' || p.marker, \
             p.membership_id FROM s, p"
        ),
    },
    // T-0244 S2: the copy of a payslip of a reopened run; its run is created in the same statement.
    // T-0244 S4 follow-ups (0107): a payslip file needs an operation (with its job), an employee and a file of the
    // same tenant (composite FKs): the fixture creates them first. The run is not a foreign key.
    TenantTable {
        name: "public.payroll_payslip_files",
        insert: with_params!(
            employee_cte!(),
            ", j AS (INSERT INTO jobs (tenant_id, kind, payload) \
                    SELECT tenant_id, 'demo.echo', jsonb_build_object('marker', marker) FROM p RETURNING tenant_id, id), \
             o AS (INSERT INTO async_operations (tenant_id, kind, idempotency_key, subject_id, \
                    requested_by_membership_id, job_id) \
                    SELECT j.tenant_id, 'demo.echo', gen_random_uuid(), gen_random_uuid(), p.membership_id, j.id \
                    FROM j, p RETURNING tenant_id, id), \
             f AS (INSERT INTO files (tenant_id, owner_type, owner_id, file_name, content_type, size_bytes, sha256, \
                    uploaded_by_membership_id) SELECT p.tenant_id, 'qa_record', gen_random_uuid(), p.marker, \
                    'application/pdf', 10, sha256('synthetic'::bytea), p.membership_id FROM p RETURNING tenant_id, id) \
             INSERT INTO payroll_payslip_files (tenant_id, operation_id, run_id, employee_id, employee_code, file_id, \
                    owner_ref, run_calculated_at, made_while_locked) \
             SELECT o.tenant_id, o.id, gen_random_uuid(), e.id, 'QA1', f.id, gen_random_uuid(), now(), false \
             FROM o, e, f"
        ),
    },
    TenantTable {
        name: "public.payroll_reopened_payslips",
        insert: with_params!(
            employee_cte!(),
            ", r AS (INSERT INTO payroll_runs (tenant_id, legal_entity_id, period_start, period_end) \
                    SELECT tenant_id, id, DATE '2026-01-01', DATE '2026-01-31' FROM l RETURNING tenant_id, id) \
             INSERT INTO payroll_reopened_payslips (tenant_id, run_id, reopen_count, employee_id, employee_code, \
             gross_amount, deduction_amount, net_amount, employer_contribution, lines, facts, locked_at) \
             SELECT r.tenant_id, r.id, 1, e.id, 'QA1', 100, 0, 100, 0, '[]', '{}', now() FROM r, e"
        ),
    },
    TenantTable {
        name: "public.payroll_run_entries",
        insert: with_params!(
            employee_cte!(),
            ", r AS (INSERT INTO payroll_runs (tenant_id, legal_entity_id, period_start, period_end) \
                    SELECT tenant_id, id, DATE '2026-01-01', DATE '2026-01-31' FROM l RETURNING tenant_id, id) \
             INSERT INTO payroll_run_entries (tenant_id, run_id, employee_id, kind, code, amount, note) \
             SELECT r.tenant_id, r.id, e.id, 'ADDITION', 'BONUS', 100, p.marker FROM r, e, p"
        ),
    },
    // T-0280 S5 (0141): a note on a person in a run.
    TenantTable {
        name: "public.payroll_run_notes",
        insert: with_params!(
            employee_cte!(),
            ", r AS (INSERT INTO payroll_runs (tenant_id, legal_entity_id, period_start, period_end) \
                    SELECT tenant_id, id, DATE '2026-01-01', DATE '2026-01-31' FROM l RETURNING tenant_id, id) \
             INSERT INTO payroll_run_notes (tenant_id, run_id, employee_id, body, created_by_membership_id) \
             SELECT r.tenant_id, r.id, e.id, p.marker, m.id FROM r, e, p, \
                    LATERAL (SELECT id FROM user_memberships WHERE tenant_id = p.tenant_id LIMIT 1) m"
        ),
    },
    // T-0280 S7 (0167): what was decided about somebody who joined in a month whose run was locked without him.
    TenantTable {
        name: "public.payroll_late_joiners",
        insert: with_params!(
            employee_cte!(),
            ", r AS (INSERT INTO payroll_runs (tenant_id, legal_entity_id, period_start, period_end) \
                    SELECT tenant_id, id, DATE '2026-01-01', DATE '2026-01-31' FROM l RETURNING tenant_id, id) \
             INSERT INTO payroll_late_joiners (tenant_id, run_id, employee_id, month_start, decided_in_month, joined_on, decision, amount, items, \
                    employed_days, reason, decided_by_membership_id) \
             SELECT r.tenant_id, r.id, e.id, DATE '2026-01-01', DATE '2026-02-01', DATE '2026-01-11', 'PAID_OTHERWISE', 100, '[]', 21, \
                    'Synthetic ' || p.marker, m.id FROM r, e, p, \
                    LATERAL (SELECT id FROM user_memberships WHERE tenant_id = p.tenant_id LIMIT 1) m"
        ),
    },
    // T-0294 (0178): a locked payslip that HR left as it was paid.
    TenantTable {
        name: "public.payroll_late_leave_left",
        insert: with_params!(
            employee_cte!(),
            ", r AS (INSERT INTO payroll_runs (tenant_id, legal_entity_id, period_start, period_end) \
                    SELECT tenant_id, id, DATE '2026-01-01', DATE '2026-01-31' FROM l RETURNING tenant_id, id) \
             INSERT INTO payroll_late_leave_left (tenant_id, run_id, employee_id, days_x100, amount, facts_digest, reason, \
                    left_by_membership_id) \
             SELECT r.tenant_id, r.id, e.id, 100, -100, repeat('a', 64), 'Synthetic ' || p.marker, m.id FROM r, e, p, \
                    LATERAL (SELECT id FROM user_memberships WHERE tenant_id = p.tenant_id LIMIT 1) m"
        ),
    },
    // T-0280 S3m-3 (0148): an amount of a run that was paid by hand.
    TenantTable {
        name: "public.payroll_outside_payments",
        insert: with_params!(
            employee_cte!(),
            ", r AS (INSERT INTO payroll_runs (tenant_id, legal_entity_id, period_start, period_end) \
                    SELECT tenant_id, id, DATE '2026-01-01', DATE '2026-01-31' FROM l RETURNING tenant_id, id) \
             INSERT INTO payroll_outside_payments (tenant_id, run_id, employee_id, code, amount, paid_on, reference, \
                    idempotency_key, recorded_by_membership_id) \
             SELECT r.tenant_id, r.id, e.id, 'BONUS', 100, DATE '2026-01-31', p.marker, gen_random_uuid(), m.id FROM r, e, p, \
                    LATERAL (SELECT id FROM user_memberships WHERE tenant_id = p.tenant_id LIMIT 1) m"
        ),
    },
    // T-0280 S5 (0147): what the last file of entries of a run did.
    TenantTable {
        name: "public.payroll_run_entry_files",
        insert: with_params!(
            employee_cte!(),
            ", r AS (INSERT INTO payroll_runs (tenant_id, legal_entity_id, period_start, period_end) \
                    SELECT tenant_id, id, DATE '2026-01-01', DATE '2026-01-31' FROM l RETURNING tenant_id, id) \
             INSERT INTO payroll_run_entry_files (tenant_id, run_id, saved_by_membership_id, saved, already_saved, refused) \
             SELECT r.tenant_id, r.id, m.id, 1, 0, 0 FROM r, p, \
                    LATERAL (SELECT id FROM user_memberships WHERE tenant_id = p.tenant_id LIMIT 1) m"
        ),
    },
    TenantTable {
        name: "public.payroll_runs",
        insert: with_params!(
            employee_cte!(),
            " INSERT INTO payroll_runs (tenant_id, legal_entity_id, period_start, period_end) \
             SELECT tenant_id, id, DATE '2026-01-01', DATE '2026-01-31' FROM l"
        ),
    },
    // T-0122 loans + end of service: parents created in the same statement (legal entity + employee
    // via `employee_cte!`, a loan next to them).
    TenantTable {
        name: "public.eos_rules",
        insert: with_params!(
            " INSERT INTO eos_rules (tenant_id, effective_from, rules) \
             SELECT tenant_id, DATE '2030-01-01' + ",
            tag_number!(),
            ", \
             jsonb_build_object('note', marker) FROM p"
        ),
    },
    // T-0290 (0160): a correction of a version, its version in the same statement.
    TenantTable {
        name: "public.eos_rule_corrections",
        insert: with_params!(
            ", v AS (INSERT INTO eos_rules (tenant_id, effective_from, rules) \
                    SELECT tenant_id, DATE '2030-01-01' + ",
            tag_number!(),
            ", '{}' FROM p \
                    RETURNING tenant_id, id) \
             INSERT INTO eos_rule_corrections (tenant_id, rules_id, seq, rules, reason, created_by_membership_id) \
             SELECT v.tenant_id, v.id, 1, jsonb_build_object('note', p.marker), 'Synthetic reason', m.id FROM v, p, \
                    LATERAL (SELECT id FROM user_memberships WHERE tenant_id = p.tenant_id LIMIT 1) m"
        ),
    },
    TenantTable {
        name: "public.eos_settlements",
        insert: with_params!(
            employee_cte!(),
            " INSERT INTO eos_settlements (tenant_id, employee_id, termination_type, last_working_day, service_days, \
             wage_base, award_amount, leave_encashment, loan_deduction, net_amount, calculation, note) \
             SELECT e.tenant_id, e.id, 'RESIGNATION', DATE '2026-12-31', 365, 100, 0, 0, 0, 0, '{}', p.marker FROM e, p"
        ),
    },
    // T-0290 S-C (0156): the company's one row of settlement settings, and what leave pay is counted on in a new pay
    // group of a new legal entity.
    TenantTable {
        name: "public.eos_settlement_settings",
        insert: with_params!(
            " INSERT INTO eos_settlement_settings (tenant_id, advance_min_days, updated_by_membership_id) \
             SELECT tenant_id, 1 + length(tag) % 10, membership_id FROM p \
             ON CONFLICT (tenant_id) DO UPDATE SET advance_min_days = EXCLUDED.advance_min_days"
        ),
    },
    TenantTable {
        name: "public.eos_group_leave_pay",
        insert: with_params!(
            employee_cte!(),
            ", g AS (INSERT INTO payroll_pay_groups (tenant_id, legal_entity_id, name_ar) \
                    SELECT l.tenant_id, l.id, left('Synthetic ' || p.marker, 100) FROM l, p \
                    RETURNING tenant_id, id) \
             INSERT INTO eos_group_leave_pay (tenant_id, pay_group_id, basis, allowance_codes, updated_by_membership_id) \
             SELECT g.tenant_id, g.id, 'BASIC_PLUS', '{HOUSING}', p.membership_id FROM g, p"
        ),
    },
    TenantTable {
        name: "public.eos_settlement_formulas",
        insert: with_params!(
            employee_cte!(),
            ", g AS (INSERT INTO payroll_pay_groups (tenant_id, legal_entity_id, name_ar) \
                    SELECT l.tenant_id, l.id, left('Synthetic ' || p.marker, 100) FROM l, p \
                    RETURNING tenant_id, id) \
             INSERT INTO eos_settlement_formulas (tenant_id, pay_group_id, formula, effective_from, seq, created_by_membership_id) \
             SELECT g.tenant_id, g.id, 'AWARD', DATE '2026-01-01', 1, p.membership_id FROM g, p"
        ),
    },
    // T-0290 S-G (0158): what hangs on a DRAFT settlement, made in the same statement.
    TenantTable {
        name: "public.eos_settlement_entries",
        insert: with_params!(
            employee_cte!(),
            ", s AS (INSERT INTO eos_settlements (tenant_id, employee_id, termination_type, last_working_day, service_days, \
               wage_base, award_amount, leave_encashment, loan_deduction, net_amount, calculation) \
               SELECT tenant_id, id, 'RESIGNATION', DATE '2026-12-31', 365, 100, 0, 0, 0, 0, '{}' FROM e \
               RETURNING tenant_id, id) \
             INSERT INTO eos_settlement_entries (tenant_id, settlement_id, kind, code, name_ar, amount, note, idempotency_key, created_by_membership_id) \
             SELECT s.tenant_id, s.id, 'ADDITION', 'SYNTHETIC', 'إضافة', 100, p.marker, gen_random_uuid(), p.membership_id FROM s, p"
        ),
    },
    // T-0290 (0181): the request an addition pays, both made in the same statement.
    TenantTable {
        name: "public.eos_settlement_requests",
        insert: with_params!(
            employee_cte!(),
            ", s AS (INSERT INTO eos_settlements (tenant_id, employee_id, termination_type, last_working_day, service_days, \
               wage_base, award_amount, leave_encashment, loan_deduction, net_amount, calculation) \
               SELECT tenant_id, id, 'RESIGNATION', DATE '2026-12-31', 365, 100, 0, 0, 0, 0, '{}' FROM e \
               RETURNING tenant_id, id), \
             n AS (INSERT INTO eos_settlement_entries (tenant_id, settlement_id, kind, code, name_ar, amount, note, idempotency_key, created_by_membership_id) \
               SELECT s.tenant_id, s.id, 'ADDITION', 'SYNTHETIC', 'إضافة', 100, p.marker, gen_random_uuid(), p.membership_id FROM s, p \
               RETURNING tenant_id, settlement_id, id) \
             INSERT INTO eos_settlement_requests (tenant_id, settlement_id, entry_id, request_kind, request_id, first_day, last_day) \
             SELECT tenant_id, settlement_id, id, 'BUSINESS_TRIP', gen_random_uuid(), DATE '2026-12-01', DATE '2026-12-02' FROM n"
        ),
    },
    TenantTable {
        name: "public.eos_settlement_edits",
        insert: with_params!(
            employee_cte!(),
            ", s AS (INSERT INTO eos_settlements (tenant_id, employee_id, termination_type, last_working_day, service_days, \
               wage_base, award_amount, leave_encashment, loan_deduction, net_amount, calculation) \
               SELECT tenant_id, id, 'RESIGNATION', DATE '2026-12-31', 365, 100, 0, 0, 0, 0, '{}' FROM e \
               RETURNING tenant_id, id) \
             INSERT INTO eos_settlement_edits (tenant_id, settlement_id, part, calculated, amount, reason, edited_by_membership_id) \
             SELECT s.tenant_id, s.id, 'AWARD', 100, 90, left('Synthetic reason ' || p.marker, 300), p.membership_id FROM s, p"
        ),
    },
    TenantTable {
        name: "public.eos_settlement_remarks",
        insert: with_params!(
            employee_cte!(),
            ", s AS (INSERT INTO eos_settlements (tenant_id, employee_id, termination_type, last_working_day, service_days, \
               wage_base, award_amount, leave_encashment, loan_deduction, net_amount, calculation) \
               SELECT tenant_id, id, 'RESIGNATION', DATE '2026-12-31', 365, 100, 0, 0, 0, 0, '{}' FROM e \
               RETURNING tenant_id, id) \
             INSERT INTO eos_settlement_remarks (tenant_id, settlement_id, body, idempotency_key, created_by_membership_id) \
             SELECT s.tenant_id, s.id, left(p.marker, 300), gen_random_uuid(), p.membership_id FROM s, p"
        ),
    },
    // T-0290 S-SHEET (0170): a waiting request on a DRAFT settlement. The FkProbes change this row.
    TenantTable {
        name: "public.eos_settlement_sheets",
        insert: with_params!(
            employee_cte!(),
            ", s AS (INSERT INTO eos_settlements (tenant_id, employee_id, termination_type, last_working_day, service_days, \
               wage_base, award_amount, leave_encashment, loan_deduction, net_amount, calculation) \
               SELECT tenant_id, id, 'RESIGNATION', DATE '2026-12-31', 365, 100, 0, 0, 0, 0, '{}' FROM e \
               RETURNING tenant_id, id) \
             INSERT INTO eos_settlement_sheets (tenant_id, settlement_id, asked_by_membership_id) \
             SELECT s.tenant_id, s.id, p.membership_id FROM s, p"
        ),
    },
    // T-0290 (0174): what a DRAFT settlement does with a changed attendance day of the same person.
    TenantTable {
        name: "public.payroll_settlement_differences",
        insert: with_params!(
            employee_cte!(),
            ", s AS (INSERT INTO eos_settlements (tenant_id, employee_id, termination_type, last_working_day, service_days, \
               wage_base, award_amount, leave_encashment, loan_deduction, net_amount, calculation) \
               SELECT tenant_id, id, 'RESIGNATION', DATE '2026-12-31', 365, 100, 0, 0, 0, 0, '{}' FROM e \
               RETURNING tenant_id, id), \
             d AS (INSERT INTO time_sheet_differences (tenant_id, version_id, employee_id, work_date, cause, day_after) \
               SELECT e.tenant_id, \
                      (SELECT current_version_id FROM time_sheets WHERE current_version_id IS NOT NULL LIMIT 1), \
                      e.id, DATE '2026-02-02', 'PUNCH', '{}' FROM e RETURNING id) \
             INSERT INTO payroll_settlement_differences (tenant_id, settlement_id, difference_id, employee_id, choice, reason, \
                    facts_digest, chosen_by_membership_id) \
             SELECT s.tenant_id, s.id, d.id, e.id, 'LEAVE_OUT', 'Synthetic ' || left(p.marker, 250), repeat('0', 64), p.membership_id \
             FROM s, d, e, p"
        ),
    },
    // T-0290 (0176): a day whose salary a DRAFT settlement pays.
    TenantTable {
        name: "public.payroll_settled_days",
        insert: with_params!(
            employee_cte!(),
            ", s AS (INSERT INTO eos_settlements (tenant_id, employee_id, termination_type, last_working_day, service_days, \
               wage_base, award_amount, leave_encashment, loan_deduction, net_amount, calculation) \
               SELECT tenant_id, id, 'RESIGNATION', DATE '2026-12-31', 365, 100, 0, 0, 0, 0, '{}' FROM e \
               RETURNING tenant_id, id, employee_id) \
             INSERT INTO payroll_settled_days (tenant_id, settlement_id, employee_id, work_date) \
             SELECT tenant_id, id, employee_id, DATE '2026-12-31' FROM s"
        ),
    },
    // T-0152 S2 (0118): the payment of a CONFIRMED settlement that has none yet. An INSERT fixture cannot confirm a
    // settlement: it takes one of the fixture tenant's (`Tenant::eos_settlement` and its siblings). Without one (no
    // or another tenant context) `f` is all null and the row is still written: the refusal is then RLS.
    TenantTable {
        name: "public.eos_settlement_payments",
        insert: with_params!(
            "INSERT INTO eos_settlement_payments (tenant_id, settlement_id, amount, paid_on, method, reference, \
             payee_note, recorded_by_membership_id) \
             SELECT p.tenant_id, COALESCE(f.id, gen_random_uuid()), COALESCE(f.net_amount, 100), DATE '2026-12-31', \
             'BANK_TRANSFER', 'TRX-1', left(p.marker, 300), p.membership_id \
             FROM p LEFT JOIN LATERAL (SELECT s.id, s.net_amount FROM eos_settlements s \
               WHERE s.status = 'CONFIRMED' AND NOT EXISTS (SELECT 1 FROM eos_settlement_payments o \
                 WHERE o.tenant_id = s.tenant_id AND o.settlement_id = s.id) ORDER BY s.id LIMIT 1) AS f ON true"
        ),
    },
    // T-0152 (0123): the reversal of a payment that is not reversed yet; the same rule for `f`.
    TenantTable {
        name: "public.eos_settlement_payment_reversals",
        insert: with_params!(
            "INSERT INTO eos_settlement_payment_reversals (tenant_id, settlement_id, payment_id, reason, \
             idempotency_key, reversed_by_membership_id) \
             SELECT p.tenant_id, COALESCE(f.settlement_id, gen_random_uuid()), COALESCE(f.id, gen_random_uuid()), \
             left('Synthetic reason ' || p.marker, 300), gen_random_uuid(), p.membership_id \
             FROM p LEFT JOIN LATERAL (SELECT y.id, y.settlement_id FROM eos_settlement_payments y \
               WHERE NOT EXISTS (SELECT 1 FROM eos_settlement_payment_reversals r \
                 WHERE r.tenant_id = y.tenant_id AND r.payment_id = y.id) ORDER BY y.id LIMIT 1) AS f ON true"
        ),
    },
    // T-0152 (0074): an exit case of its own employee, and a history row of one.
    TenantTable {
        name: "public.exit_cases",
        insert: with_params!(
            employee_cte!(),
            " INSERT INTO exit_cases (tenant_id, employee_id, initiated_by, legal_reason, notice_date, last_working_day, \
             notice_required_days, notice_given_days, internal_reason) \
             SELECT e.tenant_id, e.id, 'EMPLOYER', 'CLOSURE', DATE '2026-12-01', DATE '2026-12-31', 0, 30, \
             left(p.marker, 200) FROM e, p"
        ),
    },
    TenantTable {
        name: "public.exit_case_events",
        insert: with_params!(
            employee_cte!(),
            ", c AS (INSERT INTO exit_cases (tenant_id, employee_id, initiated_by, legal_reason, notice_date, \
                 last_working_day, notice_required_days, notice_given_days) \
                 SELECT tenant_id, id, 'NONE', 'RETIREMENT', DATE '2026-12-01', DATE '2026-12-31', 0, 30 FROM e \
                 RETURNING tenant_id, id) \
             INSERT INTO exit_case_events (tenant_id, case_id, kind, changes) \
             SELECT c.tenant_id, c.id, 'CREATED', jsonb_build_object('note', p.marker) FROM c, p"
        ),
    },
    // T-0257 (0115): a waiting resignation request of its own employee.
    TenantTable {
        name: "public.resignation_requests",
        insert: with_params!(
            employee_cte!(),
            " INSERT INTO resignation_requests (tenant_id, employee_id, requested_on, last_working_day, reason_code, \
             reason_note, notice_required_days, notice_given_days, notice_shortfall_days, requested_by_membership_id) \
             SELECT e.tenant_id, e.id, DATE '2026-12-01', DATE '2026-12-31', 'OTHER', left(p.marker, 500), 30, 30, 0, \
             p.membership_id FROM e, p"
        ),
    },
    TenantTable {
        name: "public.loan_installments",
        insert: with_params!(
            employee_cte!(),
            ", n AS (INSERT INTO loans (tenant_id, employee_id, kind, principal, installment_count, first_month) \
                    SELECT tenant_id, id, 'LOAN', 1000, 1, DATE '2027-01-01' FROM e RETURNING tenant_id, id) \
             INSERT INTO loan_installments (tenant_id, loan_id, seq, due_month, amount) \
             SELECT tenant_id, id, 1, DATE '2027-01-01', 1000 FROM n"
        ),
    },
    // T-0154 loans lifecycle: the parent loan (and its employee) are created in the same statement.
    TenantTable {
        name: "public.loan_change_requests",
        insert: with_params!(
            employee_cte!(),
            ", n AS (INSERT INTO loans (tenant_id, employee_id, kind, principal, installment_count, first_month) \
                    SELECT tenant_id, id, 'LOAN', 1000, 1, DATE '2027-01-01' FROM e RETURNING tenant_id, id, employee_id) \
             INSERT INTO loan_change_requests (tenant_id, loan_id, employee_id, kind, reason, requested_by_membership_id) \
             SELECT n.tenant_id, n.id, n.employee_id, 'POSTPONE', p.marker, p.membership_id FROM n, p"
        ),
    },
    TenantTable {
        name: "public.loan_consents",
        insert: with_params!(
            employee_cte!(),
            ", n AS (INSERT INTO loans (tenant_id, employee_id, kind, principal, installment_count, first_month) \
                    SELECT tenant_id, id, 'LOAN', 1000, 1, DATE '2027-01-01' FROM e RETURNING tenant_id, id) \
             INSERT INTO loan_consents (tenant_id, loan_id, seq, answer, principal, installment, month, together, \
             monthly_wage, share_bp, limit_bp, loans, answered_by_membership_id) \
             SELECT n.tenant_id, n.id, 1, 'AGREED', 1000, 1000, DATE '2027-01-01', 1000, 5000, 2000, 1000, \
                    jsonb_build_array(p.marker), p.membership_id FROM n, p"
        ),
    },
    TenantTable {
        name: "public.loan_disbursement_corrections",
        insert: with_params!(
            employee_cte!(),
            ", n AS (INSERT INTO loans (tenant_id, employee_id, kind, principal, installment_count, first_month) \
                    SELECT tenant_id, id, 'LOAN', 1000, 1, DATE '2027-01-01' FROM e RETURNING tenant_id, id) \
             INSERT INTO loan_disbursement_corrections (tenant_id, loan_id, seq, paid_on, method, reason, \
             corrected_by_membership_id) \
             SELECT n.tenant_id, n.id, 1, DATE '2027-01-15', 'CASH', 'Synthetic ' || p.marker, p.membership_id FROM n, p"
        ),
    },
    TenantTable {
        name: "public.loan_events",
        insert: with_params!(
            employee_cte!(),
            ", n AS (INSERT INTO loans (tenant_id, employee_id, kind, principal, installment_count, first_month) \
                    SELECT tenant_id, id, 'LOAN', 1000, 1, DATE '2027-01-01' FROM e RETURNING tenant_id, id, employee_id) \
             INSERT INTO loan_events (tenant_id, loan_id, kind, reason, actor_membership_id) \
             SELECT n.tenant_id, n.id, 'POSTPONED', p.marker, p.membership_id FROM n, p"
        ),
    },
    TenantTable {
        name: "public.loan_skipped_months",
        insert: with_params!(
            employee_cte!(),
            ", n AS (INSERT INTO loans (tenant_id, employee_id, kind, principal, installment_count, first_month, note) \
                    SELECT e.tenant_id, e.id, 'LOAN', 1000, 1, DATE '2027-01-01', p.marker FROM e, p RETURNING tenant_id, id) \
             INSERT INTO loan_skipped_months (tenant_id, loan_id, month, amount, counted, skipped_by_membership_id) \
             SELECT n.tenant_id, n.id, DATE '2027-01-01', 1000, false, p.membership_id FROM n, p"
        ),
    },
    TenantTable {
        name: "public.loan_additions",
        insert: with_params!(
            employee_cte!(),
            ", n AS (INSERT INTO loans (tenant_id, employee_id, kind, principal, installment_count, first_month) \
                    SELECT tenant_id, id, 'LOAN', 1000, 1, DATE '2027-01-01' FROM e RETURNING tenant_id, id) \
             INSERT INTO loan_additions (tenant_id, loan_id, field, body, added_by_membership_id) \
             SELECT n.tenant_id, n.id, 'GUARANTORS', p.marker, p.membership_id FROM n, p"
        ),
    },
    TenantTable {
        name: "public.loan_payments",
        insert: with_params!(
            employee_cte!(),
            ", n AS (INSERT INTO loans (tenant_id, employee_id, kind, principal, installment_count, first_month) \
                    SELECT tenant_id, id, 'LOAN', 1000, 1, DATE '2027-01-01' FROM e RETURNING tenant_id, id, employee_id) \
             INSERT INTO loan_payments (tenant_id, loan_id, amount, paid_on, method, effect, note, \
             recorded_by_membership_id) \
             SELECT n.tenant_id, n.id, 100, DATE '2027-01-15', 'CASH', 'FULL', p.marker, p.membership_id FROM n, p"
        ),
    },
    // T-0279 S4 (0130): a type of loan of the company.
    TenantTable {
        name: "public.loan_types",
        insert: with_params!(
            "INSERT INTO loan_types (tenant_id, kind, name_ar, name_en, description) \
             SELECT tenant_id, 'LOAN', 'QA ' || left(md5(tag), 12), 'QA ' || left(md5(tag), 12), marker FROM p"
        ),
    },
    // T-0280 S4c (0137): what a new legal entity states of the loan policy and of a new type of loan.
    TenantTable {
        name: "public.loan_entity_policies",
        insert: with_params!(
            ", l AS (INSERT INTO legal_entities (tenant_id, name_ar, name_en) \
                     SELECT tenant_id, 'منشأة ' || tag, marker FROM p RETURNING tenant_id, id) \
             INSERT INTO loan_entity_policies (tenant_id, legal_entity_id, max_wage_multiple) \
             SELECT tenant_id, id, 3 FROM l"
        ),
    },
    TenantTable {
        name: "public.loan_type_entities",
        insert: with_params!(
            ", l AS (INSERT INTO legal_entities (tenant_id, name_ar, name_en) \
                     SELECT tenant_id, 'منشأة ' || tag, marker FROM p RETURNING tenant_id, id), \
             t AS (INSERT INTO loan_types (tenant_id, kind, name_ar, name_en) \
                   SELECT tenant_id, 'LOAN', 'QA ' || left(md5(tag), 12), 'QA ' || left(md5(tag), 12) FROM p \
                   RETURNING tenant_id, id) \
             INSERT INTO loan_type_entities (tenant_id, loan_type_id, legal_entity_id, stopped) \
             SELECT t.tenant_id, t.id, l.id, false FROM t, l"
        ),
    },
    TenantTable {
        name: "public.loans",
        insert: with_params!(
            employee_cte!(),
            " INSERT INTO loans (tenant_id, employee_id, kind, principal, installment_count, first_month, note) \
             SELECT e.tenant_id, e.id, 'ADVANCE', 1000, 1, DATE '2027-01-01', p.marker FROM e, p"
        ),
    },
    // T-0111 files: metadata only (the bytes are in object storage); a link's file is created in the
    // same statement, its hash is random.
    TenantTable {
        name: "public.files",
        insert: with_params!(
            "INSERT INTO files (tenant_id, owner_type, owner_id, file_name, content_type, size_bytes, sha256, \
             uploaded_by_membership_id) SELECT p.tenant_id, 'qa_record', gen_random_uuid(), p.marker, \
             'application/pdf', 10, sha256('synthetic'::bytea), p.membership_id FROM p"
        ),
    },
    TenantTable {
        name: "public.file_links",
        insert: with_params!(
            ", f AS (INSERT INTO files (tenant_id, owner_type, owner_id, file_name, content_type, size_bytes, sha256, \
                     uploaded_by_membership_id) SELECT p.tenant_id, 'qa_record', gen_random_uuid(), p.marker, \
                     'application/pdf', 10, sha256('synthetic'::bytea), p.membership_id FROM p RETURNING tenant_id, id) \
             INSERT INTO file_links (tenant_id, file_id, membership_id, token_hash, expires_at) \
             SELECT f.tenant_id, f.id, p.membership_id, sha256(convert_to(gen_random_uuid()::text, 'UTF8')), \
             now() + interval '1 minute' FROM f, p"
        ),
    },
    // T-0123 letters: a letter gets its own employee (`employee_cte!`); a company has ONE template
    // per (type, language), so the template fixture is an upsert (the positive control runs after
    // the seed in the same tenant; INSERT ... ON CONFLICT still goes through RLS WITH CHECK).
    TenantTable {
        name: "public.hr_letters",
        insert: with_params!(
            employee_cte!(),
            " INSERT INTO hr_letters (tenant_id, employee_id, letter_type, language, purpose, \
             requested_by_membership_id) \
             SELECT e.tenant_id, e.id, 'NOC', 'AR', p.marker, p.membership_id FROM e, p"
        ),
    },
    TenantTable {
        name: "public.letter_templates",
        insert: with_params!(
            " INSERT INTO letter_templates (tenant_id, letter_type, language, title, body) \
             SELECT tenant_id, 'EXPERIENCE', 'EN', marker, 'Fixture {{employee.name}}' FROM p \
             ON CONFLICT (tenant_id, letter_type, language) DO UPDATE SET title = EXCLUDED.title"
        ),
    },
    // T-0176 S1: a company letter kind (the code derives from the fresh tag), and a version of a
    // kind created in the same statement.
    TenantTable {
        name: "public.letter_kinds",
        insert: with_params!(
            " INSERT INTO letter_kinds (tenant_id, code, origin, name_ar, name_en) \
             SELECT tenant_id, 'co_' || tag, 'COMPANY', 'نوع خطاب', marker FROM p"
        ),
    },
    TenantTable {
        name: "public.letter_template_versions",
        insert: with_params!(
            ", k AS (INSERT INTO letter_kinds (tenant_id, code, origin, name_ar, name_en) \
                    SELECT tenant_id, 'co_v_' || tag, 'COMPANY', 'نوع خطاب', marker FROM p \
                    RETURNING tenant_id, code) \
             INSERT INTO letter_template_versions (tenant_id, kind_code, language, version_no, title, body) \
             SELECT k.tenant_id, k.code, 'EN', 1, p.marker, 'Fixture {{employee.name}}' FROM k, p"
        ),
    },
    // T-0176 S2: a letter number series of a new legal entity (one series per entity; the prefix
    // derives from the fresh tag), and a counter of a series created in the same statement.
    TenantTable {
        name: "public.letter_number_series",
        insert: with_params!(
            ", l AS (INSERT INTO legal_entities (tenant_id, name_ar, name_en) \
                    SELECT tenant_id, 'منشأة', marker FROM p RETURNING tenant_id, id) \
             INSERT INTO letter_number_series (tenant_id, legal_entity_id, prefix, year_basis, padding) \
             SELECT l.tenant_id, l.id, upper(left(md5(p.tag), 12)), 'GREGORIAN', 3 FROM l, p"
        ),
    },
    TenantTable {
        name: "public.letter_number_counters",
        insert: with_params!(
            ", l AS (INSERT INTO legal_entities (tenant_id, name_ar, name_en) \
                    SELECT tenant_id, 'منشأة', marker FROM p RETURNING tenant_id, id), \
               s AS (INSERT INTO letter_number_series (tenant_id, legal_entity_id, prefix, year_basis, padding) \
                    SELECT l.tenant_id, l.id, upper(left(md5('c' || p.tag), 12)), 'NONE', 3 FROM l, p \
                    RETURNING tenant_id, id) \
             INSERT INTO letter_number_counters (tenant_id, series_id, year, next_value) \
             SELECT tenant_id, id, 0, 1 FROM s"
        ),
    },
    // T-0173 S2 e-mail outbox: a mail; a mail and a notice made in the statement, then its item; a
    // refused address hashed from the fresh user (one open row per address).
    TenantTable {
        name: "public.email_outbox",
        insert: with_params!(
            " INSERT INTO email_outbox (tenant_id, membership_id, purpose) SELECT tenant_id, membership_id, 'TEST' FROM p"
        ),
    },
    TenantTable {
        name: "public.email_outbox_items",
        insert: with_params!(
            ", o AS (INSERT INTO email_outbox (tenant_id, membership_id, purpose) \
                    SELECT tenant_id, membership_id, 'NOTICE' FROM p RETURNING tenant_id, id), \
             n AS (INSERT INTO notifications (tenant_id, recipient_membership_id, kind, entity_type, entity_id, dedupe_key) \
                   SELECT tenant_id, membership_id, 'LETTER_READY', 'HR_LETTER', gen_random_uuid(), 'qa-mail:' || tag FROM p \
                   RETURNING id) \
             INSERT INTO email_outbox_items (tenant_id, outbox_id, notification_id) SELECT o.tenant_id, o.id, n.id FROM o, n"
        ),
    },
    TenantTable {
        name: "public.email_suppressions",
        insert: with_params!(
            " INSERT INTO email_suppressions (tenant_id, membership_id, reason, address_sha256) \
             SELECT tenant_id, membership_id, 'PERMANENT_REFUSAL', sha256(convert_to(user_id::text || tag, 'UTF8')) FROM p"
        ),
    },
    // T-0173 e-mail: one preference row per member and one sending server per company, so both
    // fixtures are upserts (as letter_templates above).
    TenantTable {
        name: "public.email_preferences",
        insert: with_params!(
            " INSERT INTO email_preferences (tenant_id, membership_id, language, mode) \
             SELECT tenant_id, membership_id, 'EN', 'DAILY' FROM p \
             ON CONFLICT (tenant_id, membership_id) DO UPDATE SET mode = EXCLUDED.mode"
        ),
    },
    TenantTable {
        name: "public.email_transports",
        insert: with_params!(
            " INSERT INTO email_transports (tenant_id, host, port, security, username, from_address) \
             SELECT tenant_id, 'smtp-' || tag || '.example.test', 587, 'STARTTLS', 'qa', 'qa@example.test' FROM p \
             ON CONFLICT (tenant_id) DO UPDATE SET host = EXCLUDED.host"
        ),
    },
    // T-0124 custody + discipline: parents created in the same statement (legal entity + employee
    // via `employee_cte!`, an asset next to them).
    TenantTable {
        name: "public.custody_assets",
        insert: with_params!(
            " INSERT INTO custody_assets (tenant_id, asset_code, category, name, note) \
             SELECT tenant_id, 'qa_' || tag, 'LAPTOP', marker, marker FROM p"
        ),
    },
    TenantTable {
        name: "public.custody_assignments",
        insert: with_params!(
            employee_cte!(),
            ", a AS (INSERT INTO custody_assets (tenant_id, asset_code, category, name) \
                    SELECT tenant_id, 'qa_' || tag, 'PHONE', marker FROM p RETURNING tenant_id, id) \
             INSERT INTO custody_assignments (tenant_id, asset_id, employee_id, assigned_on, condition_out, note) \
             SELECT a.tenant_id, a.id, e.id, DATE '2026-02-01', 'GOOD', p.marker FROM a, e, p"
        ),
    },
    // T-0154 B2 custody lifecycle: a request gets its own type and employee.
    TenantTable {
        name: "public.custody_types",
        insert: with_params!(
            " INSERT INTO custody_types (tenant_id, category, name_ar, name_en) \
             SELECT tenant_id, 'TOOL', 'qa_' || tag, marker FROM p"
        ),
    },
    TenantTable {
        name: "public.custody_undertakings",
        insert: with_params!(
            " INSERT INTO custody_undertakings (tenant_id, version, text_ar, text_en, created_by_membership_id) \
             SELECT tenant_id, 100 + ",
            tag_number!(),
            ", marker || ' undertaking', marker || ' undertaking', \
             membership_id FROM p"
        ),
    },
    TenantTable {
        name: "public.custody_damage_cases",
        insert: with_params!(
            employee_cte!(),
            ", a AS (INSERT INTO custody_assets (tenant_id, asset_code, category, name) \
                    SELECT tenant_id, 'qa_d_' || tag, 'KEY', marker FROM p RETURNING tenant_id, id), \
              s AS (INSERT INTO custody_assignments (tenant_id, asset_id, employee_id, assigned_on, condition_out) \
                    SELECT a.tenant_id, a.id, e.id, DATE '2026-02-01', 'GOOD' FROM a, e RETURNING tenant_id, id, employee_id) \
             INSERT INTO custody_damage_cases (tenant_id, assignment_id, employee_id, cause, description, estimated_cost, \
             opened_by_membership_id) \
             SELECT s.tenant_id, s.id, s.employee_id, 'DAMAGED', p.marker || ' damage', 1000, p.membership_id FROM s, p"
        ),
    },
    TenantTable {
        name: "public.custody_requests",
        insert: with_params!(
            employee_cte!(),
            ", t AS (INSERT INTO custody_types (tenant_id, category, name_ar, name_en) \
                    SELECT tenant_id, 'KEY', 'qa_r_' || tag, marker FROM p RETURNING tenant_id, id) \
             INSERT INTO custody_requests (tenant_id, employee_id, kind, type_id, wanted_on, reason, \
             requested_by_membership_id) \
             SELECT t.tenant_id, e.id, 'ISSUE', t.id, DATE '2027-01-01', p.marker, p.membership_id FROM t, e, p"
        ),
    },
    TenantTable {
        name: "public.discipline_violation_types",
        insert: with_params!(
            " INSERT INTO discipline_violation_types (tenant_id, code, category, name_ar, name_en, penalties) \
             SELECT tenant_id, 'qa_' || tag, 'WORK_HOURS', 'مخالفة', marker, '[{}, {}, {}, {}]' FROM p"
        ),
    },
    TenantTable {
        name: "public.discipline_violations",
        insert: with_params!(
            employee_cte!(),
            " INSERT INTO discipline_violations (tenant_id, employee_id, violation_code, occurred_on, discovered_on, \
             prior_count, occurrence, penalty_kind, daily_wage, deduction_amount, investigation_notes) \
             SELECT e.tenant_id, e.id, 'qa_' || p.tag, DATE '2026-03-01', DATE '2026-03-01', 0, 1, 'WRITTEN_WARNING', \
             0, 0, p.marker FROM e, p"
        ),
    },
    // T-0142: the employee's statement and his objection, each on a violation of the same statement.
    TenantTable {
        name: "public.discipline_violation_responses",
        insert: with_params!(
            employee_cte!(),
            ", v AS (INSERT INTO discipline_violations (tenant_id, employee_id, violation_code, occurred_on, discovered_on, \
                    prior_count, occurrence, penalty_kind, daily_wage, deduction_amount, investigation_notes) \
                    SELECT e.tenant_id, e.id, 'qa_' || p.tag, DATE '2026-03-01', DATE '2026-03-01', 0, 1, 'WRITTEN_WARNING', \
                    0, 0, p.marker FROM e, p RETURNING tenant_id, id, employee_id) \
             INSERT INTO discipline_violation_responses (tenant_id, violation_id, employee_id, statement, statement_at) \
             SELECT v.tenant_id, v.id, v.employee_id, p.marker, now() FROM v, p"
        ),
    },
    TenantTable {
        name: "public.discipline_objections",
        insert: with_params!(
            employee_cte!(),
            ", v AS (INSERT INTO discipline_violations (tenant_id, employee_id, violation_code, occurred_on, discovered_on, \
                    prior_count, occurrence, penalty_kind, daily_wage, deduction_amount, investigation_notes) \
                    SELECT e.tenant_id, e.id, 'qa_' || p.tag, DATE '2026-03-01', DATE '2026-03-01', 0, 1, 'WRITTEN_WARNING', \
                    0, 0, p.marker FROM e, p RETURNING tenant_id, id, employee_id) \
             INSERT INTO discipline_objections (tenant_id, violation_id, employee_id, filed_by_membership_id, text, \
             objection_deadline, answer_due_on) \
             SELECT v.tenant_id, v.id, v.employee_id, p.membership_id, p.marker, DATE '2026-12-31', DATE '2027-01-15' FROM v, p"
        ),
    },
    // T-0299: the numbers of the module, the exemption from a penalty and what a manager reported.
    TenantTable {
        name: "public.discipline_counters",
        insert: with_params!(
            " INSERT INTO discipline_counters AS c (tenant_id, kind, last_number) SELECT tenant_id, 'REPORT', 1 FROM p \
             ON CONFLICT (tenant_id, kind) DO UPDATE SET last_number = c.last_number + 1"
        ),
    },
    TenantTable {
        name: "public.discipline_categories",
        insert: with_params!(
            " INSERT INTO discipline_categories (tenant_id, code, name_ar, name_en) \
             SELECT tenant_id, 'QA_' || upper(tag), 'فئة', marker FROM p"
        ),
    },
    // T-0327: how serious a violation can be.
    TenantTable {
        name: "public.discipline_severities",
        insert: with_params!(
            " INSERT INTO discipline_severities (tenant_id, code, name_ar, name_en, position) \
             SELECT tenant_id, 'QA_' || upper(tag), 'درجة', marker, 10 FROM p"
        ),
    },
    TenantTable {
        name: "public.discipline_exemptions",
        insert: with_params!(
            employee_cte!(),
            ", v AS (INSERT INTO discipline_violations (tenant_id, employee_id, violation_code, occurred_on, discovered_on, \
                    prior_count, occurrence, penalty_kind, daily_wage, deduction_amount, investigation_notes) \
                    SELECT e.tenant_id, e.id, 'qa_' || p.tag, DATE '2026-03-01', DATE '2026-03-01', 0, 1, 'WRITTEN_WARNING', \
                    0, 0, p.marker FROM e, p RETURNING tenant_id, id, employee_id) \
             INSERT INTO discipline_exemptions (tenant_id, violation_id, employee_id, reason, exempted_by_membership_id, \
             given_up_amount, taken_amount) \
             SELECT v.tenant_id, v.id, v.employee_id, 'qa reason ' || p.marker, p.membership_id, 0, 0 FROM v, p"
        ),
    },
    TenantTable {
        name: "public.discipline_reports",
        insert: with_params!(
            employee_cte!(),
            " INSERT INTO discipline_reports (tenant_id, employee_id, violation_code, occurred_on, reported_on, description, \
             reported_by_membership_id) \
             SELECT e.tenant_id, e.id, 'qa_' || p.tag, DATE '2026-03-01', DATE '2026-03-01', p.marker, p.membership_id \
             FROM e, p"
        ),
    },
    // T-0148 tasks tables. Task numbers / counter years are random so repeated inserts never clash.
    TenantTable {
        name: "public.task_templates",
        insert: with_params!(
            " INSERT INTO task_templates (tenant_id, name_ar, name_en, title_pattern, details) \
             SELECT tenant_id, 'قالب', marker, marker, marker FROM p"
        ),
    },
    TenantTable {
        name: "public.task_rules",
        insert: with_params!(
            " INSERT INTO task_rules (tenant_id, event_code, name_ar, name_en, lines, enabled) \
             SELECT tenant_id, 'REQUEST_APPROVED', 'قاعدة', marker, \
             jsonb_build_array(jsonb_build_object('title', marker)), false FROM p"
        ),
    },
    // T-0199: a run of a rule created in the same statement, and a step of such a run.
    TenantTable {
        name: "public.task_rule_runs",
        insert: with_params!(
            rule_cte!(),
            " INSERT INTO task_rule_runs (tenant_id, rule_id, event_code, source_ref, outcome, plan) \
             SELECT r.tenant_id, r.id, 'REQUEST_APPROVED', gen_random_uuid(), 'MATCHED', \
             jsonb_build_object('marker', p.marker) FROM r, p"
        ),
    },
    TenantTable {
        name: "public.task_rule_steps",
        insert: with_params!(
            rule_cte!(),
            ", u AS (INSERT INTO task_rule_runs (tenant_id, rule_id, event_code, source_ref, outcome, plan) \
                    SELECT r.tenant_id, r.id, 'REQUEST_APPROVED', gen_random_uuid(), 'MATCHED', \
                    jsonb_build_object('marker', p.marker) FROM r, p RETURNING tenant_id, id) \
             INSERT INTO task_rule_steps (tenant_id, run_id, line, outcome) \
             SELECT tenant_id, id, 0, 'CONDITION_FALSE' FROM u"
        ),
    },
    // T-0258 S1 (0113): an exit plan and the rule that holds its lines, in the same statement.
    TenantTable {
        name: "public.exit_plans",
        insert: with_params!(
            rule_cte!(),
            " INSERT INTO exit_plans (tenant_id, rule_id, audience) \
             SELECT r.tenant_id, r.id, jsonb_build_object('marker', p.marker) FROM r, p"
        ),
    },
    // T-0209 (0179): a task of the company, and the same as a task of an approval path.
    TenantTable {
        name: "public.company_tasks",
        insert: with_params!(
            " INSERT INTO company_tasks (tenant_id, module, name_ar, name_en, due_days, assignee_kind, \
             assignee_membership_id) \
             SELECT tenant_id, 'GENERAL', 'مهمة', marker, 3, 'PERSON', membership_id FROM p"
        ),
    },
    TenantTable {
        name: "public.approval_chain_tasks",
        insert: with_params!(
            rule_cte!(),
            ", c AS (INSERT INTO company_tasks (tenant_id, module, name_ar, name_en, due_days, assignee_kind, \
                    assignee_membership_id) \
                    SELECT tenant_id, 'GENERAL', 'مهمة', marker, 3, 'PERSON', membership_id FROM p \
                    RETURNING tenant_id, id) \
             INSERT INTO approval_chain_tasks (tenant_id, rule_id, company_task_id, position) \
             SELECT r.tenant_id, r.id, c.id, 0 FROM r, c"
        ),
    },
    TenantTable {
        name: "public.task_series",
        insert: with_params!(
            " INSERT INTO task_series (tenant_id, creator_membership_id, frequency, next_due_on, lead_days) \
             SELECT tenant_id, membership_id, 'DAILY', DATE '2026-12-31', 3 FROM p"
        ),
    },
    TenantTable {
        name: "public.task_counters",
        insert: with_params!(
            " INSERT INTO task_counters (tenant_id, year, last_value) \
             SELECT tenant_id, 2000 + ",
            tag_number!(),
            ", 1 FROM p"
        ),
    },
    TenantTable {
        name: "public.tasks",
        insert: with_params!(
            " INSERT INTO tasks (tenant_id, number, title, details, source, creator_membership_id, \
             assignee_membership_id, proof_mode) \
             SELECT tenant_id, ",
            task_number!(),
            ", marker, marker, 'MANUAL', membership_id, membership_id, 'SELF' FROM p"
        ),
    },
    TenantTable {
        name: "public.task_checklist_items",
        insert: with_params!(
            task_cte!(),
            " INSERT INTO task_checklist_items (tenant_id, task_id, position, text) \
             SELECT t.tenant_id, t.id, 0, p.marker FROM t, p"
        ),
    },
    TenantTable {
        name: "public.task_comments",
        insert: with_params!(
            task_cte!(),
            " INSERT INTO task_comments (tenant_id, task_id, author_membership_id, body) \
             SELECT t.tenant_id, t.id, p.membership_id, p.marker FROM t, p"
        ),
    },
    TenantTable {
        name: "public.task_events",
        insert: with_params!(
            task_cte!(),
            " INSERT INTO task_events (tenant_id, task_id, kind, actor_membership_id, reason) \
             SELECT t.tenant_id, t.id, 'CREATED', p.membership_id, p.marker FROM t, p"
        ),
    },
    // T-0119 today tables: the receipt's alert is created in the same statement.
    TenantTable {
        name: "public.today_alert_receipts",
        insert: with_params!(
            ", a AS (INSERT INTO today_alerts (tenant_id, kind, threshold_days, subject_id, due_date) \
                    SELECT tenant_id, 'APPROVAL_OVERDUE', 0, gen_random_uuid(), DATE '2026-12-01' FROM p \
                    RETURNING tenant_id, id) \
             INSERT INTO today_alert_receipts (tenant_id, alert_id, membership_id, read_at) \
             SELECT a.tenant_id, a.id, p.membership_id, now() FROM a, p"
        ),
    },
    TenantTable {
        name: "public.today_alerts",
        insert: with_params!(
            employee_cte!(),
            " INSERT INTO today_alerts (tenant_id, kind, threshold_days, employee_id, subject_id, due_date) \
             SELECT tenant_id, 'CONTRACT_ENDING', 30, id, gen_random_uuid(), DATE '2027-01-01' FROM e"
        ),
    },
    // T-0091: one open invite per (tenant, e-mail) → the e-mail carries `p.tag`.
    TenantTable {
        name: "public.user_invites",
        insert: with_params!(
            "INSERT INTO user_invites (tenant_id, email, role_codes, token_hash, expires_at, invited_by_membership_id) \
             SELECT tenant_id, 'qa-' || tag || '@example.test', ARRAY['owner'], sha256(convert_to(tag || marker, 'UTF8')), \
                    clock_timestamp() + interval '1 hour', membership_id FROM p"
        ),
    },
    // `p.user_id` is always a fresh user (the fixture creates one per call).
    TenantTable {
        name: "public.user_memberships",
        insert: with_params!(
            "INSERT INTO user_memberships (tenant_id, user_id) SELECT tenant_id, user_id FROM p"
        ),
    },
];

/// Synthetic global permission the fixtures grant (`qa` module).
pub const FIXTURE_PERMISSION: &str = "qa.isolation.read";

/// ADR-0002 A1.1 global tables (no RLS) that exist today. Every entry must exist (no stale entries)
/// and no runtime role holds ANY privilege on it, table or column level (A1.1, A1.7). A global
/// reference table that the runtime may read gets `runtime_select: true` (none yet).
///
/// T-0091 (reduced by ADR-0017 D7, migration 0011) added the four `auth_*` identity tables: login
/// state, back-channel jti cache, event-feed mark, pre-tenant security events.
#[derive(Debug, Clone, Copy)]
pub struct GlobalTable {
    pub name: &'static str,
    pub runtime_select: bool,
    /// A1.7: carries a `tenant_id` column but is reached only through the definer functions.
    pub has_tenant_id: bool,
}

pub const GLOBAL_TABLES: &[GlobalTable] = &[
    GlobalTable {
        name: "public._sqlx_migrations",
        runtime_select: false,
        has_tenant_id: false,
    },
    GlobalTable {
        name: "public.auth_backchannel_jti",
        runtime_select: false,
        has_tenant_id: false,
    },
    GlobalTable {
        name: "public.auth_idp_event_marks",
        runtime_select: false,
        has_tenant_id: false,
    },
    GlobalTable {
        name: "public.auth_login_states",
        runtime_select: false,
        has_tenant_id: false,
    },
    GlobalTable {
        name: "public.auth_security_events",
        runtime_select: false,
        has_tenant_id: false,
    },
    GlobalTable {
        name: "public.job_claims",
        runtime_select: false,
        has_tenant_id: true,
    },
    GlobalTable {
        name: "public.permissions",
        runtime_select: false,
        has_tenant_id: false,
    },
    GlobalTable {
        name: "public.sessions",
        runtime_select: false,
        has_tenant_id: true,
    },
    GlobalTable {
        name: "public.tenants",
        runtime_select: false,
        has_tenant_id: false,
    },
    GlobalTable {
        name: "public.users",
        runtime_select: false,
        has_tenant_id: false,
    },
];

/// The app roles and the FULL (recursive) set of roles each one is a member of (bootstrap/roles.sql,
/// T-0080). I-SQL-8: anything else (app_definer for a runtime role, pg_read_all_data,
/// pg_write_all_data, pg_maintain, rds_superuser …) fails CI.
pub const ROLE_MEMBERSHIPS: &[(&str, &[&str])] = &[
    ("app_definer", &[]),
    ("app_migrator", &["app_definer"]),
    ("app_user", &[]),
    ("app_worker", &[]),
];

/// The only policies besides `tenant_isolation` (`schema.table`, policy): FOR SELECT TO app_definer,
/// so the auth_* definer functions can read memberships across tenants (migration 0003). Any other
/// policy fails I-SQL-8: a permissive policy is OR-ed with tenant_isolation and widens it.
pub const DEFINER_READ_POLICIES: &[(&str, &str)] = &[
    // T-0123: the public letter check `letters_verify` (column grant: hash, type, issue date,
    // status only; migration 0023).
    ("public.hr_letters", "definer_read"),
    ("public.membership_roles", "definer_read"),
    // T-0091: pre-auth invite lookup + accept (ADR-0002 A2.4 rule 3, migration 0011).
    ("public.user_invites", "definer_read"),
    ("public.user_memberships", "definer_read"),
];

/// The runtime roles every SQL-layer test runs as.
pub const RUNTIME_ROLES: [&str; 2] = ["app_user", "app_worker"];

/// What a composite-FK probe points at in tenant B (the attacked tenant).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FkTarget {
    Membership,
    RoleId,
    /// A role code that exists ONLY in B.
    RoleCode,
    LegalEntity,
    /// A job of B (T-0110: the ledger and schedules point at jobs).
    Job,
    /// An approval request type of B (T-0113).
    ApprovalRequestType,
    /// An approval request of B (T-0113).
    ApprovalRequest,
    /// A salary change of B (T-0280 S7).
    ContractPayChange,
    /// T-0117 people targets.
    OrgUnit,
    Position,
    Employee,
    /// A leave type (version) of B (T-0118).
    LeaveType,
    /// A shift of B (T-0120).
    Shift,
    /// A payroll run of B (T-0121).
    PayrollRun,
    /// A transfer of salaries of B (T-0261).
    PayrollTransfer,
    /// A loan of B (T-0122).
    Loan,
    /// A trip policy and a trip city of B (T-0283).
    TripPolicy,
    HourPolicy,
    TripCity,
    /// A business trip of B (T-0270).
    Trip,
    /// A type of loan of B, of the kind LOAN (T-0279 S4).
    LoanType,
    /// A letter template of B (T-0123).
    LetterTemplate,
    /// The code of a company letter kind of B (T-0176; a text key, not an id).
    LetterKindCode,
    /// A wording version of a letter kind of B (T-0176 S2).
    LetterTemplateVersion,
    /// A letter number series of B (T-0176 S2).
    LetterNumberSeries,
    /// A Today-board alert of B (T-0119).
    TodayAlert,
    /// A custody asset of B (T-0124).
    CustodyAsset,
    /// T-0154 B2: a custody type, an undertaking, a request and an assignment of B.
    CustodyType,
    CustodyUndertaking,
    CustodyRequest,
    CustodyAssignment,
    /// A violation of B (T-0142).
    Violation,
    /// T-0148 tasks targets: a template, a rule, a series and a task of B.
    TaskTemplate,
    TaskRule,
    /// T-0209: a task of the company of B.
    CompanyTask,
    TaskSeries,
    TaskRuleRun,
    Task,
    /// T-0154: a loan change request and a loan payment of B.
    LoanChangeRequest,
    LoanPayment,
    LoanSkippedMonth,
    /// T-0111: an uploaded file of B.
    File,
    /// T-0149: an attendance sheet of B and its confirmed version.
    TimeSheet,
    TimeSheetVersion,
    /// T-0290 (0174): a changed day of it.
    TimeSheetDifference,
    /// T-0200: a work location of B and a waiting employment change of B's employee.
    WorkLocation,
    EmploymentChange,
    /// T-0237: an attendance policy of B.
    TimePolicy,
    /// T-0172: an employee group of B.
    EmployeeGroup,
    /// T-0238: a company-defined employee field of B.
    CustomField,
    /// T-0242: a punch of B and a punch location group of B.
    TimePunch,
    PunchLocationGroup,
    /// T-0152: an exit case of B.
    ExitCase,
    /// T-0290 (0160): a version of the end-of-service rules of B.
    EosRules,
    /// T-0152 S2: a CONFIRMED settlement of B.
    EosSettlement,
    /// T-0290 (0181): an addition of that settlement.
    EosSettlementEntry,
    /// T-0152 (0123): a payment of a settlement of B that is not reversed, and a reversal of B.
    EosSettlementPayment,
    EosSettlementPaymentReversal,
    /// T-0242 S4: an objection (grievance) of B.
    Objection,
    /// T-0242 S3: a bound phone of B's employee.
    TimeDevice,
    /// T-0252 S1: an annual leave entitlement of B.
    LeaveEntitlement,
    /// T-0116 (0085): an approved leave request of B.
    LeaveRequest,
    /// T-0249 S1: a business unit and a grade of B.
    BusinessUnit,
    Grade,
    /// T-0249 S2: an area of B.
    Area,
    /// T-0264 S1: a half-entered person of B and his pre-hire space.
    EmployeeDraft,
    PrehireSpace,
    /// T-0173 S2: a notification of B and a mail of B.
    Notification,
    EmailOutbox,
    /// T-0211 S1: a contract of B's employee and a line of his employment history.
    Contract,
    EmploymentEvent,
    /// T-0244 S7: B's open salary hold.
    SalaryHold,
    /// T-0244 S4 follow-ups: a queued operation of B.
    AsyncOperation,
    /// T-0250 S1: a pay group of B.
    PayGroup,
    /// T-0250 S3: an approval chain of B.
    ApprovalChain,
}

/// I-SQL-7: one probe per foreign key between two tenant tables. Run as a runtime role inside tenant
/// A with `$1` = a real B value and again with a random value: both must fail with the SAME SQLSTATE,
/// message and detail (values masked), or the error tells A that B's value exists.
/// `$1` is bound as text; the statement casts it. `$2` = A's tenant id, `$3` = A's bare membership
/// (no role assignment yet, so no unique key can fire before the FK does).
#[derive(Debug, Clone, Copy)]
pub struct FkProbe {
    /// `schema.table.constraint`, as the catalog names it.
    pub constraint: &'static str,
    pub target: FkTarget,
    pub statement: &'static str,
}

pub const FK_PROBES: &[FkProbe] = &[
    // T-0113 approvals. A probe that needs a valid A parent next to the attacked FK creates it in
    // the same statement (its code derives from $1, so both runs get their own).
    FkProbe {
        constraint: "public.approval_chains.approval_chains_request_type_fk",
        target: FkTarget::ApprovalRequestType,
        statement: "INSERT INTO approval_chains (tenant_id, request_type_id, name, priority, steps) \
                    VALUES ($2, $1::uuid, 'probe', 0, '[{}]')",
    },
    // T-0130: a notification for another tenant's member.
    FkProbe {
        constraint: "public.notifications.notifications_recipient_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO notifications (tenant_id, recipient_membership_id, kind, entity_type, entity_id, \
                    dedupe_key) VALUES ($2, $1::uuid, 'LETTER_READY', 'HR_LETTER', gen_random_uuid(), 'probe')",
    },
    // T-0173: e-mail preferences for another tenant's member.
    FkProbe {
        constraint: "public.email_preferences.email_preferences_membership_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO email_preferences (tenant_id, membership_id) VALUES ($2, $1::uuid)",
    },
    // T-0173 S2: a mail to another tenant's member, a resend of its mail, items of its mail or notice,
    // a suppression of its member. An item takes an own notice that has no mail yet (else the
    // once-per-notice key would fire before the FK).
    FkProbe {
        constraint: "public.email_outbox.email_outbox_membership_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO email_outbox (tenant_id, membership_id, purpose) VALUES ($2, $1::uuid, 'TEST')",
    },
    FkProbe {
        constraint: "public.email_outbox.email_outbox_resent_from_fk",
        target: FkTarget::EmailOutbox,
        statement: "INSERT INTO email_outbox (tenant_id, membership_id, purpose, resent_from) \
                    VALUES ($2, $3, 'NOTICE', $1::uuid)",
    },
    FkProbe {
        constraint: "public.email_outbox_items.email_outbox_items_outbox_fk",
        target: FkTarget::EmailOutbox,
        statement: "INSERT INTO email_outbox_items (tenant_id, outbox_id, notification_id) \
                    VALUES ($2, $1::uuid, (SELECT n.id FROM notifications AS n WHERE n.tenant_id = $2 \
                      AND NOT EXISTS (SELECT 1 FROM email_outbox_items AS i \
                                      WHERE i.tenant_id = $2 AND i.notification_id = n.id) LIMIT 1))",
    },
    FkProbe {
        constraint: "public.email_outbox_items.email_outbox_items_notification_fk",
        target: FkTarget::Notification,
        statement: "INSERT INTO email_outbox_items (tenant_id, outbox_id, notification_id) \
                    VALUES ($2, (SELECT id FROM email_outbox WHERE tenant_id = $2 LIMIT 1), $1::uuid)",
    },
    FkProbe {
        constraint: "public.email_suppressions.email_suppressions_membership_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO email_suppressions (tenant_id, membership_id, reason) VALUES ($2, $1::uuid, 'HR_MARKED')",
    },
    // T-0147 form versions: another tenant's type, creator or publisher.
    FkProbe {
        constraint: "public.approval_form_versions.approval_form_versions_request_type_fk",
        target: FkTarget::ApprovalRequestType,
        statement: "INSERT INTO approval_form_versions (tenant_id, request_type_id, version, created_by_membership_id) \
                    VALUES ($2, $1::uuid, 1, $3)",
    },
    FkProbe {
        constraint: "public.approval_form_versions.approval_form_versions_created_by_fk",
        target: FkTarget::Membership,
        statement: "WITH t AS (INSERT INTO approval_request_types (tenant_id, code, name_ar, name_en) \
                    VALUES ($2, 'probe_fc_' || md5($1), 'x', 'x') RETURNING id) \
                    INSERT INTO approval_form_versions (tenant_id, request_type_id, version, created_by_membership_id) \
                    SELECT $2, t.id, 1, $1::uuid FROM t",
    },
    FkProbe {
        constraint: "public.approval_form_versions.approval_form_versions_published_by_fk",
        target: FkTarget::Membership,
        statement: "UPDATE approval_form_versions SET published_at = now(), published_by_membership_id = $1::uuid \
                    WHERE tenant_id = $2 AND published_at IS NULL",
    },
    FkProbe {
        constraint: "public.approval_delegations.approval_delegations_from_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO approval_delegations (tenant_id, from_membership_id, to_membership_id, starts_on, \
                    ends_on, created_by_membership_id) VALUES ($2, $1::uuid, $3, '2026-12-01', '2026-12-02', $3)",
    },
    FkProbe {
        constraint: "public.approval_delegations.approval_delegations_request_type_fk",
        target: FkTarget::ApprovalRequestType,
        statement: "INSERT INTO approval_delegations (tenant_id, from_membership_id, to_membership_id, request_type_id, \
                    starts_on, ends_on, created_by_membership_id) \
                    VALUES ($2, $3, $3, $1::uuid, '2026-12-01', '2026-12-02', $3)",
    },
    FkProbe {
        constraint: "public.approval_delegations.approval_delegations_to_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO approval_delegations (tenant_id, from_membership_id, to_membership_id, starts_on, \
                    ends_on, created_by_membership_id) VALUES ($2, $3, $1::uuid, '2026-12-01', '2026-12-02', $3)",
    },
    FkProbe {
        constraint: "public.approval_history.approval_history_actor_fk",
        target: FkTarget::Membership,
        statement: "WITH t AS (INSERT INTO approval_request_types (tenant_id, code, name_ar, name_en) \
                    VALUES ($2, 'probe_' || md5($1), 'x', 'x') RETURNING id), \
                    r AS (INSERT INTO approval_requests (tenant_id, request_type_id, requester_membership_id, subject_ref, \
                    chain_id, chain_version, steps, current_step, assignee_role_code) \
                    SELECT $2, t.id, $3, $3, gen_random_uuid(), 1, '[]', 1, 'owner' FROM t RETURNING id) \
                    INSERT INTO approval_history (tenant_id, request_id, round, event, actor_membership_id) \
                    SELECT $2, r.id, 1, 'SUBMIT', $1::uuid FROM r",
    },
    FkProbe {
        constraint: "public.approval_history.approval_history_request_fk",
        target: FkTarget::ApprovalRequest,
        statement: "INSERT INTO approval_history (tenant_id, request_id, round, event) VALUES ($2, $1::uuid, 1, 'SUBMIT')",
    },
    FkProbe {
        constraint: "public.approval_requests.approval_requests_request_type_fk",
        target: FkTarget::ApprovalRequestType,
        statement: "INSERT INTO approval_requests (tenant_id, request_type_id, requester_membership_id, subject_ref, \
                    chain_id, chain_version, steps, current_step, assignee_role_code) \
                    VALUES ($2, $1::uuid, $3, $3, gen_random_uuid(), 1, '[]', 1, 'owner')",
    },
    FkProbe {
        constraint: "public.approval_requests.approval_requests_requester_fk",
        target: FkTarget::Membership,
        statement: "WITH t AS (INSERT INTO approval_request_types (tenant_id, code, name_ar, name_en) \
                    VALUES ($2, 'probe_' || md5($1), 'x', 'x') RETURNING id) \
                    INSERT INTO approval_requests (tenant_id, request_type_id, requester_membership_id, subject_ref, \
                    chain_id, chain_version, steps, current_step, assignee_role_code) \
                    SELECT $2, t.id, $1::uuid, $3, gen_random_uuid(), 1, '[]', 1, 'owner' FROM t",
    },
    // T-0117 people FKs. The employee probes use A's own seeded legal entity for the other FK.
    FkProbe {
        constraint: "public.contracts.contracts_tenant_id_employee_id_fkey",
        target: FkTarget::Employee,
        statement: "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, weekly_hours, basic_salary) \
                    VALUES ($2, $1::uuid, 'INDEFINITE', DATE '2026-01-01', 48, 100000)",
    },
    FkProbe {
        constraint: "public.employees.employees_tenant_id_legal_entity_id_fkey",
        target: FkTarget::LegalEntity,
        statement: "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
                    family_name_en, nationality, gender, hire_date, legal_entity_id) \
                    VALUES ($2, 'probe', 'أ', 'ب', 'A', 'B', 'SAU', 'MALE', DATE '2026-01-01', $1::uuid)",
    },
    FkProbe {
        constraint: "public.employees.employees_tenant_id_manager_id_fkey",
        target: FkTarget::Employee,
        statement: "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
                    family_name_en, nationality, gender, hire_date, legal_entity_id, manager_id) \
                    SELECT $2, 'probe', 'أ', 'ب', 'A', 'B', 'SAU', 'MALE', DATE '2026-01-01', id, $1::uuid \
                    FROM legal_entities WHERE tenant_id = $2 LIMIT 1",
    },
    FkProbe {
        constraint: "public.employees.employees_tenant_id_org_unit_id_fkey",
        target: FkTarget::OrgUnit,
        statement: "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
                    family_name_en, nationality, gender, hire_date, legal_entity_id, org_unit_id) \
                    SELECT $2, 'probe', 'أ', 'ب', 'A', 'B', 'SAU', 'MALE', DATE '2026-01-01', id, $1::uuid \
                    FROM legal_entities WHERE tenant_id = $2 LIMIT 1",
    },
    FkProbe {
        constraint: "public.employees.employees_tenant_id_position_id_fkey",
        target: FkTarget::Position,
        statement: "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
                    family_name_en, nationality, gender, hire_date, legal_entity_id, position_id) \
                    SELECT $2, 'probe', 'أ', 'ب', 'A', 'B', 'SAU', 'MALE', DATE '2026-01-01', id, $1::uuid \
                    FROM legal_entities WHERE tenant_id = $2 LIMIT 1",
    },
    // T-0118: the employee ↔ user link and the leave FKs (A's own seeded employee / type for the
    // other FKs of the row).
    FkProbe {
        constraint: "public.employees.employees_membership_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
                    family_name_en, nationality, gender, hire_date, legal_entity_id, membership_id) \
                    SELECT $2, 'probe', 'أ', 'ب', 'A', 'B', 'SAU', 'MALE', DATE '2026-01-01', id, $1::uuid \
                    FROM legal_entities WHERE tenant_id = $2 LIMIT 1",
    },
    // T-0252 S1 (0081): an employee's entitlement names an employee and an entitlement of the same company.
    FkProbe {
        constraint: "public.leave_employee_entitlements.leave_employee_entitlements_employee_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO leave_employee_entitlements (tenant_id, employee_id, entitlement_id, effective_from, \
                    days_per_year, source) \
                    SELECT $2, $1::uuid, x.id, DATE '2026-02-01', 21, 'ASSIGNED' FROM leave_entitlements x \
                    WHERE x.tenant_id = $2 LIMIT 1",
    },
    FkProbe {
        constraint: "public.leave_employee_entitlements.leave_employee_entitlements_entitlement_fk",
        target: FkTarget::LeaveEntitlement,
        statement: "INSERT INTO leave_employee_entitlements (tenant_id, employee_id, entitlement_id, effective_from, \
                    days_per_year, source) \
                    SELECT $2, e.id, $1::uuid, DATE '2026-02-01', 21, 'ASSIGNED' FROM employees e \
                    WHERE e.tenant_id = $2 LIMIT 1",
    },
    // T-0252 S3 (0082): an employee's own leave year and a year-end line name an employee of the same company.
    FkProbe {
        constraint: "public.leave_employee_balance_years.leave_employee_balance_years_employee_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO leave_employee_balance_years (tenant_id, employee_id, balance_year) \
                    VALUES ($2, $1::uuid, 'CALENDAR')",
    },
    FkProbe {
        constraint: "public.leave_year_end_corrections.leave_year_end_corrections_employee_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO leave_year_end_corrections (tenant_id, employee_id, leave_type_code, year_end, \
                    lapsed_x100, reason, corrected_by_membership_id) \
                    VALUES ($2, $1::uuid, 'annual', DATE '2027-01-01', 0, 'Probe', $3)",
    },
    FkProbe {
        constraint: "public.leave_year_end_corrections.leave_year_end_corrections_corrected_by_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO leave_year_end_corrections (tenant_id, employee_id, leave_type_code, year_end, \
                    lapsed_x100, reason, corrected_by_membership_id) \
                    SELECT $2, e.id, 'annual', DATE '2027-01-01', 0, 'Probe', $1::uuid \
                    FROM employees e WHERE e.tenant_id = $2 LIMIT 1",
    },
    // 0085 (T-0116 d681-1, q681-1): a correction names a written line of the same company, and the request that wrote
    // it of the same company (a line of A is written first in the request probe, so only the request can fail).
    FkProbe {
        constraint: "public.leave_year_end_corrections.leave_year_end_corrections_line_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO leave_year_end_corrections (tenant_id, employee_id, leave_type_code, year_end, \
                    lapsed_x100, reason, corrected_by_membership_id) \
                    VALUES ($2, $1::uuid, 'annual', DATE '2027-01-01', 0, 'Probe', $3)",
    },
    FkProbe {
        constraint: "public.leave_year_end_corrections.leave_year_end_corrections_request_fk",
        target: FkTarget::LeaveRequest,
        statement: "WITH y AS (INSERT INTO leave_year_end_lines (tenant_id, employee_id, leave_type_code, year_end, \
                    held_x100, kept_x100, lapsed_x100, rule) \
                    SELECT $2, e.id, 'annual', DATE '2031-01-01', 0, 0, 0, 'RESET' FROM employees e \
                    WHERE e.tenant_id = $2 LIMIT 1 RETURNING tenant_id, employee_id) \
                    INSERT INTO leave_year_end_corrections (tenant_id, employee_id, leave_type_code, year_end, \
                    lapsed_x100, reason, leave_request_id) \
                    SELECT y.tenant_id, y.employee_id, 'annual', DATE '2031-01-01', 0, 'Probe', $1::uuid FROM y",
    },
    FkProbe {
        constraint: "public.leave_year_end_lines.leave_year_end_lines_employee_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO leave_year_end_lines (tenant_id, employee_id, leave_type_code, year_end, held_x100, \
                    kept_x100, lapsed_x100, rule) VALUES ($2, $1::uuid, 'annual', DATE '2027-01-01', 0, 0, 0, 'RESET')",
    },
    FkProbe {
        constraint: "public.leave_balances.leave_balances_employee_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO leave_balances (tenant_id, employee_id, leave_type_code) VALUES ($2, $1::uuid, 'annual')",
    },
    // T-0153 (0184): each row of A is whole but for one foreign parent, and of a leave on which no change waits
    // (leave_changes_one_open would answer before the foreign key).
    FkProbe {
        constraint: "public.leave_changes.leave_changes_leave_fk",
        target: FkTarget::LeaveRequest,
        statement: "INSERT INTO leave_changes (tenant_id, leave_request_id, employee_id, kind, end_date_before, \
                    end_date_after, days_change_x100, approval_request_id, requested_by_membership_id) \
                    SELECT $2, $1::uuid, e.id, 'EXTEND', DATE '2026-04-01', DATE '2026-04-02', 100, a.id, $3 \
                    FROM employees e, approval_requests a WHERE e.tenant_id = $2 AND a.tenant_id = $2 LIMIT 1",
    },
    FkProbe {
        constraint: "public.leave_changes.leave_changes_employee_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO leave_changes (tenant_id, leave_request_id, employee_id, kind, end_date_before, \
                    end_date_after, days_change_x100, approval_request_id, requested_by_membership_id) \
                    SELECT $2, r.id, $1::uuid, 'EXTEND', DATE '2026-04-01', DATE '2026-04-02', 100, a.id, $3 \
                    FROM leave_requests r, approval_requests a WHERE r.tenant_id = $2 AND a.tenant_id = $2 \
                    AND NOT EXISTS (SELECT 1 FROM leave_changes c WHERE c.tenant_id = r.tenant_id \
                    AND c.leave_request_id = r.id) LIMIT 1",
    },
    FkProbe {
        constraint: "public.leave_changes.leave_changes_approval_fk",
        target: FkTarget::ApprovalRequest,
        statement: "INSERT INTO leave_changes (tenant_id, leave_request_id, employee_id, kind, end_date_before, \
                    end_date_after, days_change_x100, approval_request_id, requested_by_membership_id) \
                    SELECT $2, r.id, r.employee_id, 'EXTEND', DATE '2026-04-01', DATE '2026-04-02', 100, $1::uuid, $3 \
                    FROM leave_requests r WHERE r.tenant_id = $2 \
                    AND NOT EXISTS (SELECT 1 FROM leave_changes c WHERE c.tenant_id = r.tenant_id \
                    AND c.leave_request_id = r.id) LIMIT 1",
    },
    FkProbe {
        constraint: "public.leave_changes.leave_changes_requested_by_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO leave_changes (tenant_id, leave_request_id, employee_id, kind, end_date_before, \
                    end_date_after, days_change_x100, approval_request_id, requested_by_membership_id) \
                    SELECT $2, r.id, r.employee_id, 'EXTEND', DATE '2026-04-01', DATE '2026-04-02', 100, a.id, $1::uuid \
                    FROM leave_requests r, approval_requests a WHERE r.tenant_id = $2 AND a.tenant_id = $2 \
                    AND NOT EXISTS (SELECT 1 FROM leave_changes c WHERE c.tenant_id = r.tenant_id \
                    AND c.leave_request_id = r.id) LIMIT 1",
    },
    FkProbe {
        constraint: "public.leave_requests.leave_requests_history_of_fk",
        target: FkTarget::LeaveRequest,
        statement: "INSERT INTO leave_requests (tenant_id, employee_id, leave_type_id, leave_type_code, start_date, \
                    end_date, days, pay_breakdown, status, decided_at, cancelled_at, cancelled_by_membership_id, \
                    cancel_reason, history_of_leave_id) \
                    SELECT $2, e.id, t.id, t.code, DATE '2026-02-01', DATE '2026-02-01', 1, '[]', 'CANCELLED', now(), now(), \
                    $3, 'Synthetic reason', $1::uuid \
                    FROM employees e, leave_types t WHERE e.tenant_id = $2 AND t.tenant_id = $2 LIMIT 1",
    },
    FkProbe {
        constraint: "public.leave_requests.leave_requests_approval_fk",
        target: FkTarget::ApprovalRequest,
        statement: "INSERT INTO leave_requests (tenant_id, employee_id, leave_type_id, leave_type_code, start_date, \
                    end_date, days, pay_breakdown, approval_request_id) \
                    SELECT $2, e.id, t.id, t.code, DATE '2026-02-01', DATE '2026-02-01', 1, '[]', $1::uuid \
                    FROM employees e, leave_types t WHERE e.tenant_id = $2 AND t.tenant_id = $2 LIMIT 1",
    },
    // T-0221 (0048): only an APPROVED leave can be taken back (the fixture has one).
    FkProbe {
        constraint: "public.leave_requests.leave_requests_cancelled_by_fk",
        target: FkTarget::Membership,
        statement: "UPDATE leave_requests SET status = 'CANCELLED', cancelled_at = now(), \
                    cancelled_by_membership_id = $1::uuid, cancel_reason = 'Synthetic reason' WHERE tenant_id = $2 \
                    AND id = (SELECT id FROM leave_requests WHERE tenant_id = $2 AND status = 'APPROVED' \
                    ORDER BY id LIMIT 1)",
    },
    FkProbe {
        constraint: "public.leave_requests.leave_requests_employee_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO leave_requests (tenant_id, employee_id, leave_type_id, leave_type_code, start_date, \
                    end_date, days, pay_breakdown) \
                    SELECT $2, $1::uuid, t.id, t.code, DATE '2026-02-01', DATE '2026-02-01', 1, '[]' \
                    FROM leave_types t WHERE t.tenant_id = $2 LIMIT 1",
    },
    FkProbe {
        constraint: "public.leave_requests.leave_requests_requested_by_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO leave_requests (tenant_id, employee_id, leave_type_id, leave_type_code, start_date, \
                    end_date, days, pay_breakdown, requested_by_membership_id) \
                    SELECT $2, e.id, t.id, t.code, DATE '2026-02-01', DATE '2026-02-01', 1, '[]', $1::uuid \
                    FROM employees e, leave_types t WHERE e.tenant_id = $2 AND t.tenant_id = $2 LIMIT 1",
    },
    FkProbe {
        constraint: "public.leave_requests.leave_requests_type_fk",
        target: FkTarget::LeaveType,
        statement: "INSERT INTO leave_requests (tenant_id, employee_id, leave_type_id, leave_type_code, start_date, \
                    end_date, days, pay_breakdown) \
                    SELECT $2, e.id, $1::uuid, 'annual', DATE '2026-02-01', DATE '2026-02-01', 1, '[]' \
                    FROM employees e WHERE e.tenant_id = $2 LIMIT 1",
    },
    // T-0120 attendance FKs (A's own seeded employee / shift for the other FKs of the row).
    FkProbe {
        constraint: "public.time_corrections.time_corrections_approval_fk",
        target: FkTarget::ApprovalRequest,
        statement: "INSERT INTO time_corrections (tenant_id, employee_id, work_date, check_in_at, reason, \
                    approval_request_id) \
                    SELECT $2, e.id, DATE '2026-02-01', TIMESTAMPTZ '2026-02-01 05:00Z', 'probe', $1::uuid \
                    FROM employees e WHERE e.tenant_id = $2 LIMIT 1",
    },
    FkProbe {
        constraint: "public.time_corrections.time_corrections_employee_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO time_corrections (tenant_id, employee_id, work_date, check_in_at, reason) \
                    VALUES ($2, $1::uuid, DATE '2026-02-01', TIMESTAMPTZ '2026-02-01 05:00Z', 'probe')",
    },
    FkProbe {
        constraint: "public.time_corrections.time_corrections_requested_by_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO time_corrections (tenant_id, employee_id, work_date, check_in_at, reason, \
                    requested_by_membership_id) \
                    SELECT $2, e.id, DATE '2026-02-01', TIMESTAMPTZ '2026-02-01 05:00Z', 'probe', $1::uuid \
                    FROM employees e WHERE e.tenant_id = $2 LIMIT 1",
    },
    // T-0207 (0051): hours away inside a work day. Only an APPROVED one is taken back (the fixture has one).
    FkProbe {
        constraint: "public.time_short_absences.time_short_absences_approval_fk",
        target: FkTarget::ApprovalRequest,
        statement: "INSERT INTO time_short_absences (tenant_id, employee_id, work_date, starts_at, ends_at, \
                    minutes, month_minutes, reason, approval_request_id) \
                    SELECT $2, e.id, DATE '2026-02-01', TIMESTAMPTZ '2026-02-01 05:00Z', \
                    TIMESTAMPTZ '2026-02-01 06:00Z', 60, 60, 'probe', $1::uuid \
                    FROM employees e WHERE e.tenant_id = $2 LIMIT 1",
    },
    FkProbe {
        constraint: "public.time_short_absences.time_short_absences_employee_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO time_short_absences (tenant_id, employee_id, work_date, starts_at, ends_at, \
                    minutes, month_minutes, reason) \
                    VALUES ($2, $1::uuid, DATE '2026-02-01', TIMESTAMPTZ '2026-02-01 05:00Z', \
                    TIMESTAMPTZ '2026-02-01 06:00Z', 60, 60, 'probe')",
    },
    FkProbe {
        constraint: "public.time_short_absences.time_short_absences_requested_by_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO time_short_absences (tenant_id, employee_id, work_date, starts_at, ends_at, \
                    minutes, month_minutes, reason, requested_by_membership_id) \
                    SELECT $2, e.id, DATE '2026-02-01', TIMESTAMPTZ '2026-02-01 05:00Z', \
                    TIMESTAMPTZ '2026-02-01 06:00Z', 60, 60, 'probe', $1::uuid \
                    FROM employees e WHERE e.tenant_id = $2 LIMIT 1",
    },
    FkProbe {
        constraint: "public.time_short_absences.time_short_absences_withdrawn_by_fk",
        target: FkTarget::Membership,
        statement: "UPDATE time_short_absences SET status = 'WITHDRAWN', withdrawn_at = now(), \
                    withdrawn_by_membership_id = $1::uuid, withdraw_reason = 'Synthetic reason' WHERE tenant_id = $2 \
                    AND id = (SELECT id FROM time_short_absences WHERE tenant_id = $2 AND status = 'APPROVED' \
                    ORDER BY id LIMIT 1)",
    },
    // T-0207 slice 2 (0064): overtime asked for on one day. Only an APPROVED one is taken back (the fixture has one).
    FkProbe {
        constraint: "public.time_overtime_requests.time_overtime_requests_approval_fk",
        target: FkTarget::ApprovalRequest,
        statement: "INSERT INTO time_overtime_requests (tenant_id, employee_id, work_date, minutes, reason, \
                    approval_request_id) \
                    SELECT $2, e.id, DATE '2026-02-01', 60, 'probe', $1::uuid \
                    FROM employees e WHERE e.tenant_id = $2 LIMIT 1",
    },
    FkProbe {
        constraint: "public.time_overtime_requests.time_overtime_requests_employee_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO time_overtime_requests (tenant_id, employee_id, work_date, minutes, reason) \
                    VALUES ($2, $1::uuid, DATE '2026-02-01', 60, 'probe')",
    },
    FkProbe {
        constraint: "public.time_overtime_requests.time_overtime_requests_requested_by_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO time_overtime_requests (tenant_id, employee_id, work_date, minutes, reason, \
                    requested_by_membership_id) \
                    SELECT $2, e.id, DATE '2026-02-01', 60, 'probe', $1::uuid \
                    FROM employees e WHERE e.tenant_id = $2 LIMIT 1",
    },
    FkProbe {
        constraint: "public.time_overtime_requests.time_overtime_requests_withdrawn_by_fk",
        target: FkTarget::Membership,
        statement: "UPDATE time_overtime_requests SET status = 'WITHDRAWN', withdrawn_at = now(), \
                    withdrawn_by_membership_id = $1::uuid, withdraw_reason = 'Synthetic reason' WHERE tenant_id = $2 \
                    AND id = (SELECT id FROM time_overtime_requests WHERE tenant_id = $2 AND status = 'APPROVED' \
                    ORDER BY id LIMIT 1)",
    },
    // T-0242 (0072): the place of a punch, its kept position, location groups and an employee's own location policy.
    FkProbe {
        constraint: "public.time_punches.time_punches_work_location_fk",
        target: FkTarget::WorkLocation,
        statement: "INSERT INTO time_punches (tenant_id, employee_id, punched_at, direction, source, location_verdict, \
                    work_location_id) SELECT $2, e.id, TIMESTAMPTZ '2026-02-07 05:00Z', 'IN', 'SELF_WEB', 'INSIDE', \
                    $1::uuid FROM employees e WHERE e.tenant_id = $2 ORDER BY e.id LIMIT 1",
    },
    // T-0242 S3 (0080): a phone of an employee, its binding request and who released it; a phone punch names a phone.
    FkProbe {
        constraint: "public.time_devices.time_devices_employee_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO time_devices (tenant_id, employee_id, key_hash, status, origin, bound_at) \
                    VALUES ($2, $1::uuid, sha256(convert_to(gen_random_uuid()::text, 'UTF8')), 'ACTIVE', 'FIRST_BIND', \
                    now())",
    },
    FkProbe {
        constraint: "public.time_devices.time_devices_approval_fk",
        target: FkTarget::ApprovalRequest,
        statement: "INSERT INTO time_devices (tenant_id, employee_id, key_hash, status, origin, approval_request_id) \
                    SELECT $2, e.id, sha256(convert_to(gen_random_uuid()::text, 'UTF8')), 'PENDING', 'REQUEST', \
                    $1::uuid FROM employees e WHERE e.tenant_id = $2 ORDER BY e.id LIMIT 1",
    },
    FkProbe {
        constraint: "public.time_devices.time_devices_released_by_fk",
        target: FkTarget::Membership,
        statement: "UPDATE time_devices SET status = 'RELEASED', ended_at = now(), released_by_membership_id = $1::uuid, \
                    release_reason = 'probe' WHERE tenant_id = $2 AND status = 'ACTIVE'",
    },
    FkProbe {
        constraint: "public.time_punches.time_punches_device_fk",
        target: FkTarget::TimeDevice,
        statement: "INSERT INTO time_punches (tenant_id, employee_id, punched_at, direction, source, location_verdict, \
                    device_id) SELECT $2, e.id, TIMESTAMPTZ '2026-02-08 05:00Z', 'IN', 'SELF_MOBILE', 'OUTSIDE', \
                    $1::uuid FROM employees e WHERE e.tenant_id = $2 ORDER BY e.id LIMIT 1",
    },
    // T-0242 S4 (0078).
    FkProbe {
        constraint: "public.privacy_notice_acks.privacy_notice_acks_employee_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO privacy_notice_acks (tenant_id, employee_id, notice_key, text_version, channel, shown_at) \
                    VALUES ($2, $1::uuid, 'time.self_punch', '0123456789abcdef', 'WEB', now())",
    },
    FkProbe {
        constraint: "public.privacy_legal_holds.privacy_legal_holds_employee_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO privacy_legal_holds (tenant_id, employee_id, source, reason, placed_by_membership_id) \
                    VALUES ($2, $1::uuid, 'MANUAL', 'probe', $3)",
    },
    FkProbe {
        constraint: "public.privacy_legal_holds.privacy_legal_holds_violation_fk",
        target: FkTarget::Violation,
        statement: "INSERT INTO privacy_legal_holds (tenant_id, employee_id, source, violation_id, reason, \
                    placed_by_membership_id) \
                    SELECT $2, e.id, 'DISCIPLINE_VIOLATION', $1::uuid, 'probe', $3 FROM employees e \
                    WHERE e.tenant_id = $2 ORDER BY e.id LIMIT 1",
    },
    FkProbe {
        constraint: "public.privacy_legal_holds.privacy_legal_holds_objection_fk",
        target: FkTarget::Objection,
        statement: "INSERT INTO privacy_legal_holds (tenant_id, employee_id, source, objection_id, reason, \
                    placed_by_membership_id) \
                    SELECT $2, e.id, 'DISCIPLINE_OBJECTION', $1::uuid, 'probe', $3 FROM employees e \
                    WHERE e.tenant_id = $2 ORDER BY e.id LIMIT 1",
    },
    FkProbe {
        constraint: "public.privacy_legal_holds.privacy_legal_holds_placed_by_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO privacy_legal_holds (tenant_id, employee_id, source, reason, placed_by_membership_id) \
                    SELECT $2, e.id, 'MANUAL', 'probe', $1::uuid FROM employees e \
                    WHERE e.tenant_id = $2 ORDER BY e.id LIMIT 1",
    },
    FkProbe {
        constraint: "public.privacy_legal_holds.privacy_legal_holds_lifted_by_fk",
        target: FkTarget::Membership,
        statement: "UPDATE privacy_legal_holds SET lifted_by_membership_id = $1::uuid, lifted_at = now(), \
                    lift_reason = 'probe' WHERE tenant_id = $2 AND lifted_at IS NULL",
    },
    FkProbe {
        constraint: "public.time_punch_positions.time_punch_positions_punch_fk",
        target: FkTarget::TimePunch,
        statement: "INSERT INTO time_punch_positions (tenant_id, punch_id, latitude, longitude, purge_after) \
                    VALUES ($2, $1::uuid, 24.7136, 46.6753, DATE '2026-08-01')",
    },
    // T-0255 S1 (0117): accepting another company's punch, or in the name of another company's member (an own
    // punch that is not accepted yet, else the once-per-punch key would fire before the FK).
    FkProbe {
        constraint: "public.time_punch_acceptances.time_punch_acceptances_punch_fk",
        target: FkTarget::TimePunch,
        statement: "INSERT INTO time_punch_acceptances (tenant_id, punch_id, work_date, accepted_by_membership_id) \
                    VALUES ($2, $1::uuid, DATE '2026-02-01', $3)",
    },
    FkProbe {
        constraint: "public.time_punch_acceptances.time_punch_acceptances_accepted_by_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO time_punch_acceptances (tenant_id, punch_id, work_date, accepted_by_membership_id) \
                    SELECT $2, pu.id, DATE '2026-02-01', $1::uuid FROM time_punches pu WHERE pu.tenant_id = $2 \
                    AND NOT EXISTS (SELECT 1 FROM time_punch_acceptances a WHERE a.tenant_id = pu.tenant_id \
                      AND a.punch_id = pu.id) ORDER BY pu.id LIMIT 1",
    },
    FkProbe {
        constraint: "public.time_punch_location_group_items.time_punch_location_group_items_group_fk",
        target: FkTarget::PunchLocationGroup,
        statement: "INSERT INTO time_punch_location_group_items (tenant_id, group_id, work_location_id, side) \
                    SELECT $2, $1::uuid, l.id, 'BOTH' FROM work_locations l WHERE l.tenant_id = $2 ORDER BY l.id LIMIT 1",
    },
    FkProbe {
        constraint: "public.time_punch_location_group_items.time_punch_location_group_items_work_location_fk",
        target: FkTarget::WorkLocation,
        statement: "INSERT INTO time_punch_location_group_items (tenant_id, group_id, work_location_id, side) \
                    SELECT $2, g.id, $1::uuid, 'BOTH' FROM time_punch_location_groups g WHERE g.tenant_id = $2 \
                    ORDER BY g.id LIMIT 1",
    },
    FkProbe {
        constraint: "public.time_punch_reminder_mutes.time_punch_reminder_mutes_employee_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO time_punch_reminder_mutes (tenant_id, employee_id, before_start) \
                    VALUES ($2, $1::uuid, true)",
    },
    FkProbe {
        constraint: "public.time_punch_policy_overrides.time_punch_policy_overrides_employee_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO time_punch_policy_overrides (tenant_id, employee_id, policy_id, set_by_membership_id) \
                    SELECT $2, $1::uuid, p.id, $3 FROM time_policies p WHERE p.tenant_id = $2 ORDER BY p.id LIMIT 1",
    },
    FkProbe {
        constraint: "public.time_punch_policy_overrides.time_punch_policy_overrides_policy_fk",
        target: FkTarget::TimePolicy,
        statement: "INSERT INTO time_punch_policy_overrides (tenant_id, employee_id, policy_id, set_by_membership_id) \
                    SELECT $2, e.id, $1::uuid, $3 FROM employees e WHERE e.tenant_id = $2 AND NOT EXISTS \
                    (SELECT 1 FROM time_punch_policy_overrides o WHERE o.tenant_id = $2 AND o.employee_id = e.id) \
                    ORDER BY e.id LIMIT 1",
    },
    FkProbe {
        constraint: "public.time_punch_policy_overrides.time_punch_policy_overrides_set_by_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO time_punch_policy_overrides (tenant_id, employee_id, policy_id, set_by_membership_id) \
                    SELECT $2, e.id, p.id, $1::uuid FROM employees e JOIN time_policies p ON p.tenant_id = e.tenant_id \
                    WHERE e.tenant_id = $2 AND NOT EXISTS (SELECT 1 FROM time_punch_policy_overrides o \
                    WHERE o.tenant_id = $2 AND o.employee_id = e.id) ORDER BY e.id, p.id LIMIT 1",
    },
    // T-0237 (0066): whom an attendance policy covers.
    FkProbe {
        constraint: "public.time_policy_targets.time_policy_targets_policy_fk",
        target: FkTarget::TimePolicy,
        statement: "INSERT INTO time_policy_targets (tenant_id, policy_id, employee_id) \
                    SELECT $2, $1::uuid, e.id FROM employees e WHERE e.tenant_id = $2 LIMIT 1",
    },
    FkProbe {
        constraint: "public.time_policy_targets.time_policy_targets_org_unit_fk",
        target: FkTarget::OrgUnit,
        statement: "INSERT INTO time_policy_targets (tenant_id, policy_id, org_unit_id) \
                    SELECT $2, p.id, $1::uuid FROM time_policies p WHERE p.tenant_id = $2 LIMIT 1",
    },
    FkProbe {
        constraint: "public.time_policy_targets.time_policy_targets_employee_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO time_policy_targets (tenant_id, policy_id, employee_id) \
                    SELECT $2, p.id, $1::uuid FROM time_policies p WHERE p.tenant_id = $2 LIMIT 1",
    },
    // T-0237 slice 2 (0111): an employee group as the target of an attendance policy.
    FkProbe {
        constraint: "public.time_policy_targets.time_policy_targets_group_fk",
        target: FkTarget::EmployeeGroup,
        statement: "INSERT INTO time_policy_targets (tenant_id, policy_id, group_id) \
                    SELECT $2, p.id, $1::uuid FROM time_policies p WHERE p.tenant_id = $2 LIMIT 1",
    },
    // T-0172 (0068): the manager of a group, and the people named in one.
    FkProbe {
        constraint: "public.employee_groups.employee_groups_manager_employee_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO employee_groups (tenant_id, name_ar, name_en, kind, manager_employee_id) \
                    VALUES ($2, 'م ' || gen_random_uuid(), 'Probe ' || gen_random_uuid(), 'STATIC', $1::uuid)",
    },
    FkProbe {
        constraint: "public.employee_group_people.employee_group_people_group_fk",
        target: FkTarget::EmployeeGroup,
        statement: "INSERT INTO employee_group_people (tenant_id, group_id, employee_id, mode) \
                    SELECT $2, $1::uuid, e.id, 'INCLUDE' FROM employees e WHERE e.tenant_id = $2 LIMIT 1",
    },
    FkProbe {
        constraint: "public.employee_group_people.employee_group_people_employee_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO employee_group_people (tenant_id, group_id, employee_id, mode) \
                    SELECT $2, g.id, $1::uuid, 'EXCLUDE' FROM employee_groups g WHERE g.tenant_id = $2 LIMIT 1",
    },
    // T-0240 (0071): an extra manager names a group and an employee of the same company.
    FkProbe {
        constraint: "public.employee_group_managers.employee_group_managers_group_fk",
        target: FkTarget::EmployeeGroup,
        statement: "INSERT INTO employee_group_managers (tenant_id, group_id, employee_id) \
                    SELECT $2, $1::uuid, e.id FROM employees e WHERE e.tenant_id = $2 LIMIT 1",
    },
    FkProbe {
        constraint: "public.employee_group_managers.employee_group_managers_employee_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO employee_group_managers (tenant_id, group_id, employee_id) \
                    SELECT $2, g.id, $1::uuid FROM employee_groups g WHERE g.tenant_id = $2 LIMIT 1",
    },
    FkProbe {
        constraint: "public.time_punches.time_punches_employee_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO time_punches (tenant_id, employee_id, punched_at, direction, source) \
                    VALUES ($2, $1::uuid, TIMESTAMPTZ '2026-02-01 05:00Z', 'IN', 'MANUAL')",
    },
    FkProbe {
        constraint: "public.time_punches.time_punches_recorded_by_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO time_punches (tenant_id, employee_id, punched_at, direction, source, \
                    recorded_by_membership_id) \
                    SELECT $2, e.id, TIMESTAMPTZ '2026-02-01 05:00Z', 'IN', 'MANUAL', $1::uuid \
                    FROM employees e WHERE e.tenant_id = $2 LIMIT 1",
    },
    FkProbe {
        constraint: "public.time_shift_assignments.time_shift_assignments_employee_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO time_shift_assignments (tenant_id, shift_id, employee_id, effective_from) \
                    SELECT $2, s.id, $1::uuid, DATE '2026-01-01' FROM time_shifts s WHERE s.tenant_id = $2 LIMIT 1",
    },
    FkProbe {
        constraint: "public.time_shift_assignments.time_shift_assignments_org_unit_fk",
        target: FkTarget::OrgUnit,
        statement: "INSERT INTO time_shift_assignments (tenant_id, shift_id, org_unit_id, effective_from) \
                    SELECT $2, s.id, $1::uuid, DATE '2026-01-01' FROM time_shifts s WHERE s.tenant_id = $2 LIMIT 1",
    },
    FkProbe {
        constraint: "public.time_shift_assignments.time_shift_assignments_shift_fk",
        target: FkTarget::Shift,
        statement: "INSERT INTO time_shift_assignments (tenant_id, shift_id, employee_id, effective_from) \
                    SELECT $2, $1::uuid, e.id, DATE '2026-01-01' FROM employees e WHERE e.tenant_id = $2 LIMIT 1",
    },
    // T-0242 S2 (0079): the place of a shift is another tenant's work location.
    FkProbe {
        constraint: "public.time_shift_assignments.time_shift_assignments_work_location_fk",
        target: FkTarget::WorkLocation,
        statement: "INSERT INTO time_shift_assignments (tenant_id, shift_id, employee_id, effective_from, \
                    work_location_id) SELECT $2, s.id, e.id, DATE '2026-01-01', $1::uuid \
                    FROM time_shifts s, employees e WHERE s.tenant_id = $2 AND e.tenant_id = $2 \
                    ORDER BY s.id, e.id LIMIT 1",
    },
    // T-0144: a period of B's pattern, a special case of B's employee.
    FkProbe {
        constraint: "public.time_shift_periods.time_shift_periods_shift_fk",
        target: FkTarget::Shift,
        statement: "INSERT INTO time_shift_periods (tenant_id, shift_id, weekday, seq, start_time, end_time, \
                    ends_next_day) VALUES ($2, $1::uuid, 1, 3, TIME '08:00', TIME '17:00', false)",
    },
    FkProbe {
        constraint: "public.time_employee_rules.time_employee_rules_employee_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO time_employee_rules (tenant_id, employee_id, punch_exempt, ramadan_reduced, \
                    effective_from, reason_code) VALUES ($2, $1::uuid, true, false, DATE '2026-01-01', 'SENIOR')",
    },
    // T-0149 attendance month. A probe that needs a valid own sheet next to the attacked FK creates it in the same
    // statement; a difference needs a confirmed version: the one of seed_tenant.
    FkProbe {
        constraint: "public.time_sheets.time_sheets_legal_entity_fk",
        target: FkTarget::LegalEntity,
        statement: "INSERT INTO time_sheets (tenant_id, legal_entity_id, month) \
             VALUES ($2, $1::uuid, DATE '2031-01-01')",
    },
    // T-0288 S2 (0163): the sheet of a pay group, and who stands on a confirmed sheet.
    FkProbe {
        constraint: "public.time_sheets.time_sheets_pay_group_fk",
        target: FkTarget::PayGroup,
        statement: "INSERT INTO time_sheets (tenant_id, legal_entity_id, month, pay_group_id) \
             SELECT $2, id, DATE '2031-01-01', $1::uuid FROM legal_entities WHERE tenant_id = $2 ORDER BY id LIMIT 1",
    },
    FkProbe {
        constraint: "public.time_sheet_people.time_sheet_people_version_fk",
        target: FkTarget::TimeSheetVersion,
        statement: concat!(
            sheet_probe_cte!(),
            "INSERT INTO time_sheet_people (tenant_id, version_id, employee_id) SELECT $2, $1::uuid, e.id FROM e"
        ),
    },
    FkProbe {
        constraint: "public.time_sheet_people.time_sheet_people_employee_fk",
        target: FkTarget::Employee,
        statement: concat!(
            sheet_probe_cte!(),
            ", v AS (INSERT INTO time_sheet_versions (tenant_id, sheet_id, version_no, closed_through, policy, confirmed_by_membership_id) \
             SELECT $2, s.id, 1, DATE '2031-01-31', '{}', $3 FROM s RETURNING id) ",
            "INSERT INTO time_sheet_people (tenant_id, version_id, employee_id) SELECT $2, v.id, $1::uuid FROM v"
        ),
    },
    FkProbe {
        constraint: "public.time_sheet_unpaid_people.time_sheet_unpaid_people_version_fk",
        target: FkTarget::TimeSheetVersion,
        statement: concat!(
            sheet_probe_cte!(),
            "INSERT INTO time_sheet_unpaid_people (tenant_id, version_id, employee_id) SELECT $2, $1::uuid, e.id FROM e"
        ),
    },
    FkProbe {
        constraint: "public.time_sheet_unpaid_people.time_sheet_unpaid_people_employee_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO time_sheet_unpaid_people (tenant_id, version_id, employee_id) \
             SELECT $2, current_version_id, $1::uuid FROM time_sheets \
             WHERE tenant_id = $2 AND current_version_id IS NOT NULL LIMIT 1",
    },
    FkProbe {
        constraint: "public.time_sheets.time_sheets_current_version_fk",
        target: FkTarget::TimeSheetVersion,
        statement: "UPDATE time_sheets SET current_version_id = $1::uuid WHERE id = (SELECT id FROM time_sheets \
             WHERE tenant_id = $2 AND current_version_id IS NULL ORDER BY id LIMIT 1)",
    },
    FkProbe {
        constraint: "public.time_sheets.time_sheets_later_days_version_fk",
        target: FkTarget::TimeSheetVersion,
        statement: "UPDATE time_sheets SET later_days_version_id = $1::uuid WHERE id = (SELECT id FROM time_sheets \
             WHERE tenant_id = $2 ORDER BY id LIMIT 1)",
    },
    FkProbe {
        constraint: "public.time_sheet_versions.time_sheet_versions_sheet_fk",
        target: FkTarget::TimeSheet,
        statement: "INSERT INTO time_sheet_versions (tenant_id, sheet_id, version_no, closed_through, policy, confirmed_by_membership_id) \
             VALUES ($2, $1::uuid, 1, DATE '2031-01-31', '{}', $3)",
    },
    // T-0244 S6 (0116): the approval request that reviews a version.
    FkProbe {
        constraint: "public.time_sheet_versions.time_sheet_versions_review_request_fk",
        target: FkTarget::ApprovalRequest,
        statement: concat!(
            sheet_probe_cte!(),
            "INSERT INTO time_sheet_versions (tenant_id, sheet_id, version_no, closed_through, policy, \
             confirmed_by_membership_id, review_request_id) \
             SELECT $2, s.id, 1, DATE '2031-01-31', '{}', $3, $1::uuid FROM s"
        ),
    },
    FkProbe {
        constraint: "public.time_sheet_versions.time_sheet_versions_confirmed_by_fk",
        target: FkTarget::Membership,
        statement: concat!(
            sheet_probe_cte!(),
            "INSERT INTO time_sheet_versions (tenant_id, sheet_id, version_no, closed_through, policy, confirmed_by_membership_id) \
             SELECT $2, s.id, 1, DATE '2031-01-31', '{}', $1::uuid FROM s"
        ),
    },
    FkProbe {
        constraint: "public.time_sheet_days.time_sheet_days_version_fk",
        target: FkTarget::TimeSheetVersion,
        statement: concat!(
            sheet_probe_cte!(),
            "INSERT INTO time_sheet_days (tenant_id, version_id, employee_id, work_date, status) \
             SELECT $2, $1::uuid, e.id, DATE '2031-01-05', 'PRESENT' FROM e"
        ),
    },
    FkProbe {
        constraint: "public.time_sheet_days.time_sheet_days_employee_fk",
        target: FkTarget::Employee,
        statement: concat!(
            sheet_probe_cte!(),
            ", v AS (INSERT INTO time_sheet_versions (tenant_id, sheet_id, version_no, closed_through, policy, confirmed_by_membership_id) \
             SELECT $2, s.id, 1, DATE '2031-01-31', '{}', $3 FROM s RETURNING id) ",
            "INSERT INTO time_sheet_days (tenant_id, version_id, employee_id, work_date, status) \
             SELECT $2, v.id, $1::uuid, DATE '2031-01-05', 'PRESENT' FROM v"
        ),
    },
    FkProbe {
        constraint: "public.time_sheet_decisions.time_sheet_decisions_sheet_fk",
        target: FkTarget::TimeSheet,
        statement: concat!(
            sheet_probe_cte!(),
            "INSERT INTO time_sheet_decisions (tenant_id, sheet_id, employee_id, work_date, item, decision, facts, \
             decided_by_membership_id) \
             SELECT $2, $1::uuid, e.id, DATE '2031-01-05', 'ABSENCE', 'CONFIRMED', '{}', $3 FROM e"
        ),
    },
    FkProbe {
        constraint: "public.time_sheet_decisions.time_sheet_decisions_employee_fk",
        target: FkTarget::Employee,
        statement: concat!(
            sheet_probe_cte!(),
            "INSERT INTO time_sheet_decisions (tenant_id, sheet_id, employee_id, work_date, item, decision, facts, \
             decided_by_membership_id) \
             SELECT $2, s.id, $1::uuid, DATE '2031-01-05', 'ABSENCE', 'CONFIRMED', '{}', $3 FROM s"
        ),
    },
    FkProbe {
        constraint: "public.time_sheet_decisions.time_sheet_decisions_decided_by_fk",
        target: FkTarget::Membership,
        statement: concat!(
            sheet_probe_cte!(),
            "INSERT INTO time_sheet_decisions (tenant_id, sheet_id, employee_id, work_date, item, decision, facts, \
             decided_by_membership_id) \
             SELECT $2, s.id, e.id, DATE '2031-01-05', 'ABSENCE', 'CONFIRMED', '{}', $1::uuid FROM s, e"
        ),
    },
    FkProbe {
        constraint: "public.time_sheet_decisions.time_sheet_decisions_ended_by_fk",
        target: FkTarget::Membership,
        statement: "UPDATE time_sheet_decisions SET ended_by_membership_id = $1::uuid, ended_at = now() \
             WHERE id = (SELECT id FROM time_sheet_decisions WHERE tenant_id = $2 AND ended_at IS NULL ORDER BY id LIMIT 1)",
    },
    FkProbe {
        constraint: "public.time_sheet_opinions.time_sheet_opinions_sheet_fk",
        target: FkTarget::TimeSheet,
        statement: concat!(
            sheet_probe_cte!(),
            "INSERT INTO time_sheet_opinions (tenant_id, sheet_id, employee_id, work_date, item, opinion, \
             given_by_membership_id) \
             SELECT $2, $1::uuid, e.id, DATE '2031-01-05', 'ABSENCE', 'DID_NOT_ATTEND', $3 FROM e"
        ),
    },
    FkProbe {
        constraint: "public.time_sheet_opinions.time_sheet_opinions_employee_fk",
        target: FkTarget::Employee,
        statement: concat!(
            sheet_probe_cte!(),
            "INSERT INTO time_sheet_opinions (tenant_id, sheet_id, employee_id, work_date, item, opinion, \
             given_by_membership_id) \
             SELECT $2, s.id, $1::uuid, DATE '2031-01-05', 'ABSENCE', 'DID_NOT_ATTEND', $3 FROM s"
        ),
    },
    FkProbe {
        constraint: "public.time_sheet_opinions.time_sheet_opinions_given_by_fk",
        target: FkTarget::Membership,
        statement: concat!(
            sheet_probe_cte!(),
            "INSERT INTO time_sheet_opinions (tenant_id, sheet_id, employee_id, work_date, item, opinion, \
             given_by_membership_id) \
             SELECT $2, s.id, e.id, DATE '2031-01-05', 'ABSENCE', 'DID_NOT_ATTEND', $1::uuid FROM s, e"
        ),
    },
    // T-0256 S1 (0084): a ready mark names a sheet and memberships of the same company.
    FkProbe {
        constraint: "public.time_sheet_ready_days.time_sheet_ready_days_sheet_fk",
        target: FkTarget::TimeSheet,
        statement: "INSERT INTO time_sheet_ready_days (tenant_id, sheet_id, work_date, marked_by_membership_id) \
             VALUES ($2, $1::uuid, DATE '2026-02-02', $3)",
    },
    FkProbe {
        constraint: "public.time_sheet_ready_days.time_sheet_ready_days_marked_by_fk",
        target: FkTarget::Membership,
        statement: concat!(
            sheet_probe_cte!(),
            "INSERT INTO time_sheet_ready_days (tenant_id, sheet_id, work_date, marked_by_membership_id) \
             SELECT $2, s.id, DATE '2031-01-06', $1::uuid FROM s"
        ),
    },
    FkProbe {
        constraint: "public.time_sheet_ready_days.time_sheet_ready_days_ended_by_fk",
        target: FkTarget::Membership,
        statement: "UPDATE time_sheet_ready_days SET ended_by_membership_id = $1::uuid, ended_at = now() \
             WHERE id = (SELECT id FROM time_sheet_ready_days WHERE tenant_id = $2 AND ended_at IS NULL ORDER BY id LIMIT 1)",
    },
    FkProbe {
        constraint: "public.time_sheet_exclusions.time_sheet_exclusions_sheet_fk",
        target: FkTarget::TimeSheet,
        statement: concat!(
            sheet_probe_cte!(),
            "INSERT INTO time_sheet_exclusions (tenant_id, sheet_id, employee_id, reason, excluded_by_membership_id) \
             SELECT $2, $1::uuid, e.id, 'probe', $3 FROM e"
        ),
    },
    FkProbe {
        constraint: "public.time_sheet_exclusions.time_sheet_exclusions_employee_fk",
        target: FkTarget::Employee,
        statement: concat!(
            sheet_probe_cte!(),
            "INSERT INTO time_sheet_exclusions (tenant_id, sheet_id, employee_id, reason, excluded_by_membership_id) \
             SELECT $2, s.id, $1::uuid, 'probe', $3 FROM s"
        ),
    },
    FkProbe {
        constraint: "public.time_sheet_exclusions.time_sheet_exclusions_excluded_by_fk",
        target: FkTarget::Membership,
        statement: concat!(
            sheet_probe_cte!(),
            "INSERT INTO time_sheet_exclusions (tenant_id, sheet_id, employee_id, reason, excluded_by_membership_id) \
             SELECT $2, s.id, e.id, 'probe', $1::uuid FROM s, e"
        ),
    },
    FkProbe {
        constraint: "public.time_sheet_exclusions.time_sheet_exclusions_ended_by_fk",
        target: FkTarget::Membership,
        statement: "UPDATE time_sheet_exclusions SET ended_by_membership_id = $1::uuid, ended_at = now() \
             WHERE id = (SELECT id FROM time_sheet_exclusions WHERE tenant_id = $2 AND ended_at IS NULL ORDER BY id LIMIT 1)",
    },
    FkProbe {
        constraint: "public.time_sheet_differences.time_sheet_differences_version_fk",
        target: FkTarget::TimeSheetVersion,
        statement: "INSERT INTO time_sheet_differences (tenant_id, version_id, employee_id, work_date, cause, day_after) \
             SELECT $2, $1::uuid, id, DATE '2026-02-20', 'PUNCH', '{}' FROM employees WHERE tenant_id = $2 \
             ORDER BY id LIMIT 1",
    },
    FkProbe {
        constraint: "public.time_sheet_differences.time_sheet_differences_employee_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO time_sheet_differences (tenant_id, version_id, employee_id, work_date, cause, day_after) \
             SELECT $2, current_version_id, $1::uuid, DATE '2026-02-20', 'PUNCH', '{}' FROM time_sheets \
             WHERE tenant_id = $2 AND current_version_id IS NOT NULL LIMIT 1",
    },
    FkProbe {
        constraint: "public.time_sheet_differences.time_sheet_differences_settled_sheet_fk",
        target: FkTarget::TimeSheet,
        statement: "UPDATE time_sheet_differences SET status = 'ADDED', settled_sheet_id = $1::uuid, \
             decided_by_membership_id = $3, decided_at = now() \
             WHERE id = (SELECT id FROM time_sheet_differences WHERE tenant_id = $2 AND status = 'PENDING' ORDER BY id LIMIT 1)",
    },
    FkProbe {
        constraint: "public.time_sheet_differences.time_sheet_differences_decided_by_fk",
        target: FkTarget::Membership,
        statement: "UPDATE time_sheet_differences SET status = 'IGNORED', reason = 'probe', \
             decided_by_membership_id = $1::uuid, decided_at = now() \
             WHERE id = (SELECT id FROM time_sheet_differences WHERE tenant_id = $2 AND status = 'PENDING' ORDER BY id LIMIT 1)",
    },
    FkProbe {
        constraint: "public.time_sheet_events.time_sheet_events_sheet_fk",
        target: FkTarget::TimeSheet,
        statement: "INSERT INTO time_sheet_events (tenant_id, sheet_id, kind, actor_membership_id) \
             VALUES ($2, $1::uuid, 'TEAM_REVIEWED', $3)",
    },
    FkProbe {
        constraint: "public.time_sheet_events.time_sheet_events_version_fk",
        target: FkTarget::TimeSheetVersion,
        statement: "INSERT INTO time_sheet_events (tenant_id, sheet_id, kind, version_id, actor_membership_id) \
             SELECT $2, id, 'CONFIRMED', $1::uuid, $3 FROM time_sheets WHERE tenant_id = $2 ORDER BY id LIMIT 1",
    },
    FkProbe {
        constraint: "public.time_sheet_events.time_sheet_events_actor_fk",
        target: FkTarget::Membership,
        statement: concat!(
            sheet_probe_cte!(),
            "INSERT INTO time_sheet_events (tenant_id, sheet_id, kind, actor_membership_id) \
             SELECT $2, s.id, 'TEAM_REVIEWED', $1::uuid FROM s"
        ),
    },
    // T-0121 payroll FKs (A's own seeded employee / legal entity / DRAFT run for the other FKs of the
    // row; the run columns that are only UPDATE-able are probed with an UPDATE of A's runs).
    FkProbe {
        constraint: "public.payroll_pay_components.payroll_pay_components_employee_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO payroll_pay_components (tenant_id, employee_id, code, name_ar, name_en, amount, \
                    effective_from) VALUES ($2, $1::uuid, 'PROBE', 'بدل', 'probe', 100, DATE '2026-01-01')",
    },
    FkProbe {
        constraint: "public.payroll_entry_names.payroll_entry_names_created_by_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO payroll_entry_names (tenant_id, kind, name_ar, match_key, created_by_membership_id) \
                    VALUES ($2, 'DEDUCTION', 'probe', 'probe', $1::uuid)",
    },
    FkProbe {
        constraint: "public.payroll_allowances.payroll_allowances_created_by_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO payroll_allowances (tenant_id, code, name_ar, created_by_membership_id) \
                    VALUES ($2, 'PROBE', 'probe', $1::uuid)",
    },
    FkProbe {
        constraint: "public.payroll_ready_entry_types.payroll_ready_entry_types_created_by_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO payroll_ready_entry_types (tenant_id, kind, code, created_by_membership_id) \
                    VALUES ($2, 'ADDITION', 'PROBE', $1::uuid)",
    },
    FkProbe {
        constraint: "public.payroll_runs.payroll_runs_legal_entity_fk",
        target: FkTarget::LegalEntity,
        statement: "INSERT INTO payroll_runs (tenant_id, legal_entity_id, period_start, period_end) \
                    VALUES ($2, $1::uuid, DATE '2032-01-01', DATE '2032-01-31')",
    },
    // T-0250 S1: a run, a group and a member pointing at B's legal entity or group (A's own legal entity / employee).
    FkProbe {
        constraint: "public.payroll_runs.payroll_runs_pay_group_fk",
        target: FkTarget::PayGroup,
        statement: "INSERT INTO payroll_runs (tenant_id, legal_entity_id, pay_group_id, period_start, period_end) \
                    SELECT $2, l.id, $1::uuid, DATE '2033-01-01', DATE '2033-01-31' FROM legal_entities l \
                    WHERE l.tenant_id = $2 AND $3::uuid IS NOT NULL ORDER BY l.id LIMIT 1",
    },
    FkProbe {
        constraint: "public.payroll_pay_groups.payroll_pay_groups_legal_entity_fk",
        target: FkTarget::LegalEntity,
        statement: "INSERT INTO payroll_pay_groups (tenant_id, legal_entity_id, name_ar) \
                    SELECT $2, $1::uuid, 'probe' WHERE $3::uuid IS NOT NULL",
    },
    FkProbe {
        constraint: "public.payroll_pay_group_members.payroll_pay_group_members_group_fk",
        target: FkTarget::PayGroup,
        statement: "INSERT INTO payroll_pay_group_members (tenant_id, employee_id, legal_entity_id, pay_group_id, \
                    from_month) SELECT $2, e.id, e.legal_entity_id, $1::uuid, DATE '2041-01-01' FROM employees e \
                    WHERE e.tenant_id = $2 AND $3::uuid IS NOT NULL ORDER BY e.id LIMIT 1",
    },
    FkProbe {
        constraint: "public.payroll_pay_group_members.payroll_pay_group_members_employee_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO payroll_pay_group_members (tenant_id, employee_id, legal_entity_id, pay_group_id, \
                    from_month) SELECT $2, $1::uuid, g.legal_entity_id, g.id, DATE '2041-01-01' FROM payroll_pay_groups g \
                    WHERE g.tenant_id = $2 AND $3::uuid IS NOT NULL ORDER BY g.id LIMIT 1",
    },
    // T-0250 S3: a pay group approved by B's chain; a manager of B's group, B's member as a manager and as who gave it.
    FkProbe {
        constraint: "public.payroll_pay_groups.payroll_pay_groups_attendance_reviewer_fk",
        target: FkTarget::Membership,
        statement: "UPDATE payroll_pay_groups SET attendance_reviewer_membership_id = $1::uuid WHERE tenant_id = $2 \
                    AND $3::uuid IS NOT NULL",
    },
    FkProbe {
        constraint: "public.payroll_pay_groups.payroll_pay_groups_approval_chain_fk",
        target: FkTarget::ApprovalChain,
        statement: "UPDATE payroll_pay_groups SET approval_chain_id = $1::uuid WHERE tenant_id = $2 \
                    AND $3::uuid IS NOT NULL",
    },
    FkProbe {
        constraint: "public.payroll_pay_group_managers.payroll_pay_group_managers_group_fk",
        target: FkTarget::PayGroup,
        statement: "INSERT INTO payroll_pay_group_managers (tenant_id, pay_group_id, membership_id, role, \
                    created_by_membership_id) VALUES ($2, $1::uuid, $3, 'RUN_VIEWER', $3)",
    },
    FkProbe {
        constraint: "public.payroll_pay_group_managers.payroll_pay_group_managers_membership_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO payroll_pay_group_managers (tenant_id, pay_group_id, membership_id, role, \
                    created_by_membership_id) SELECT $2, g.id, $1::uuid, 'RUN_VIEWER', $3 FROM payroll_pay_groups g \
                    WHERE g.tenant_id = $2 ORDER BY g.id LIMIT 1",
    },
    FkProbe {
        constraint: "public.payroll_pay_group_managers.payroll_pay_group_managers_created_by_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO payroll_pay_group_managers (tenant_id, pay_group_id, membership_id, role, \
                    created_by_membership_id) SELECT $2, g.id, $3, 'RUN_VIEWER', $1::uuid FROM payroll_pay_groups g \
                    WHERE g.tenant_id = $2 ORDER BY g.id LIMIT 1",
    },
    FkProbe {
        constraint: "public.payroll_pay_group_windows.payroll_pay_group_windows_group_fk",
        target: FkTarget::PayGroup,
        statement: "INSERT INTO payroll_pay_group_windows (tenant_id, pay_group_id, month, ends_on) \
                    SELECT $2, $1::uuid, DATE '2041-01-01', DATE '2041-01-25' WHERE $3::uuid IS NOT NULL",
    },
    // T-0283: a destination of B's trip policy and in B's city; an employee in B's policy, and B's employee. The employee
    // next to B's policy is a new one: nobody has two policies.
    FkProbe {
        constraint: "public.payroll_trip_policy_destinations.payroll_trip_policy_destinations_policy_fk",
        target: FkTarget::TripPolicy,
        statement: "INSERT INTO payroll_trip_policy_destinations (tenant_id, policy_id, city_id, position, travel_days, \
                    accommodation, transport, food) SELECT $2, $1::uuid, c.id, 1, 0, 0, 0, 0 FROM payroll_trip_cities c \
                    WHERE c.tenant_id = $2 AND $3::uuid IS NOT NULL ORDER BY c.id LIMIT 1",
    },
    FkProbe {
        constraint: "public.payroll_trip_policy_destinations.payroll_trip_policy_destinations_city_fk",
        target: FkTarget::TripCity,
        statement: "INSERT INTO payroll_trip_policy_destinations (tenant_id, policy_id, city_id, position, travel_days, \
                    accommodation, transport, food) SELECT $2, t.id, $1::uuid, 1, 0, 0, 0, 0 FROM payroll_trip_policies t \
                    WHERE t.tenant_id = $2 AND $3::uuid IS NOT NULL ORDER BY t.id LIMIT 1",
    },
    FkProbe {
        constraint: "public.payroll_trip_policy_employees.payroll_trip_policy_employees_policy_fk",
        target: FkTarget::TripPolicy,
        statement: "INSERT INTO payroll_trip_policy_employees (tenant_id, policy_id, employee_id) \
                    SELECT $2, $1::uuid, e.id FROM employees e WHERE e.tenant_id = $2 AND $3::uuid IS NOT NULL \
                    AND NOT EXISTS (SELECT 1 FROM payroll_trip_policy_employees m WHERE m.employee_id = e.id) \
                    ORDER BY e.id LIMIT 1",
    },
    FkProbe {
        constraint: "public.payroll_trip_policy_employees.payroll_trip_policy_employees_employee_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO payroll_trip_policy_employees (tenant_id, policy_id, employee_id) \
                    SELECT $2, t.id, $1::uuid FROM payroll_trip_policies t WHERE t.tenant_id = $2 \
                    AND $3::uuid IS NOT NULL ORDER BY t.id LIMIT 1",
    },
    // T-0270 (0173): a trip of B's employee, to B's city, asked for by B's member; its approval request, who cancelled it and the
    // run that carries it (the fixture has an approved trip with an amount); the days of B's employee and of B's trip.
    FkProbe {
        constraint: "public.payroll_trips.payroll_trips_employee_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO payroll_trips (tenant_id, employee_id, city_id, first_day, last_day, purpose, accommodation, \
                    transport, food, requested_by_membership_id) SELECT $2, $1::uuid, t.city_id, t.first_day, t.last_day, 'probe', \
                    true, true, true, t.requested_by_membership_id FROM payroll_trips t WHERE t.tenant_id = $2 LIMIT 1",
    },
    FkProbe {
        constraint: "public.payroll_trips.payroll_trips_city_fk",
        target: FkTarget::TripCity,
        statement: "INSERT INTO payroll_trips (tenant_id, employee_id, city_id, first_day, last_day, purpose, accommodation, \
                    transport, food, requested_by_membership_id) SELECT $2, t.employee_id, $1::uuid, t.first_day, t.last_day, \
                    'probe', true, true, true, t.requested_by_membership_id FROM payroll_trips t WHERE t.tenant_id = $2 LIMIT 1",
    },
    FkProbe {
        constraint: "public.payroll_trips.payroll_trips_requested_by_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO payroll_trips (tenant_id, employee_id, city_id, first_day, last_day, purpose, accommodation, \
                    transport, food, requested_by_membership_id) SELECT $2, t.employee_id, t.city_id, t.first_day, t.last_day, \
                    'probe', true, true, true, $1::uuid FROM payroll_trips t WHERE t.tenant_id = $2 LIMIT 1",
    },
    FkProbe {
        constraint: "public.payroll_trips.payroll_trips_approval_fk",
        target: FkTarget::ApprovalRequest,
        statement: "UPDATE payroll_trips SET approval_request_id = $1::uuid WHERE tenant_id = $2 \
                    AND id = (SELECT id FROM payroll_trips WHERE tenant_id = $2 AND approval_request_id IS NULL ORDER BY id LIMIT 1)",
    },
    FkProbe {
        constraint: "public.payroll_trips.payroll_trips_withdrawn_by_fk",
        target: FkTarget::Membership,
        statement: "UPDATE payroll_trips SET status = 'WITHDRAWN', withdrawn_at = now(), \
                    withdrawn_by_membership_id = $1::uuid, withdraw_reason = 'Synthetic reason' WHERE tenant_id = $2 \
                    AND id = (SELECT id FROM payroll_trips WHERE tenant_id = $2 AND status = 'APPROVED' ORDER BY id LIMIT 1)",
    },
    // 0180: who set what the trip pays.
    FkProbe {
        constraint: "public.payroll_trips.payroll_trips_amount_set_by_fk",
        target: FkTarget::Membership,
        statement: "UPDATE payroll_trips SET paid_outside_run = true, amount_note = 'Synthetic note', amount_set_at = now(), \
                    amount_set_by_membership_id = $1::uuid WHERE tenant_id = $2 \
                    AND id = (SELECT id FROM payroll_trips WHERE tenant_id = $2 AND status = 'APPROVED' AND pay_run_id IS NULL ORDER BY id LIMIT 1)",
    },
    FkProbe {
        constraint: "public.payroll_trips.payroll_trips_run_fk",
        target: FkTarget::PayrollRun,
        statement: "UPDATE payroll_trips SET pay_run_id = $1::uuid, pay_way = 'IN_RUN' WHERE tenant_id = $2 \
                    AND id = (SELECT id FROM payroll_trips WHERE tenant_id = $2 AND status = 'APPROVED' ORDER BY id LIMIT 1)",
    },
    FkProbe {
        constraint: "public.time_trip_days.time_trip_days_employee_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO time_trip_days (tenant_id, employee_id, trip_id, first_day, last_day) \
                    SELECT $2, $1::uuid, t.id, t.first_day, t.last_day FROM payroll_trips t WHERE t.tenant_id = $2 \
                    AND NOT EXISTS (SELECT 1 FROM time_trip_days d WHERE d.trip_id = t.id) ORDER BY t.id LIMIT 1",
    },
    FkProbe {
        constraint: "public.time_trip_days.time_trip_days_trip_fk",
        target: FkTarget::Trip,
        statement: "INSERT INTO time_trip_days (tenant_id, employee_id, trip_id, first_day, last_day) \
                    SELECT $2, e.id, $1::uuid, DATE '2026-02-01', DATE '2026-02-01' FROM employees e WHERE e.tenant_id = $2 \
                    ORDER BY e.id LIMIT 1",
    },
    // T-0297 (0175): tickets of B's employee, asked for by B's member; the approval request, who cancelled it and the run that carries it
    // (the fixture has an approved request with an amount, and one that waits).
    FkProbe {
        constraint: "public.payroll_ticket_requests.payroll_ticket_requests_employee_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO payroll_ticket_requests (tenant_id, employee_id, year, family_members, requested_by_membership_id) \
                    SELECT $2, $1::uuid, 2030, 0, t.requested_by_membership_id FROM payroll_ticket_requests t \
                    WHERE t.tenant_id = $2 LIMIT 1",
    },
    FkProbe {
        constraint: "public.payroll_ticket_requests.payroll_ticket_requests_requested_by_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO payroll_ticket_requests (tenant_id, employee_id, year, family_members, requested_by_membership_id) \
                    SELECT $2, t.employee_id, 2031, 0, $1::uuid FROM payroll_ticket_requests t WHERE t.tenant_id = $2 LIMIT 1",
    },
    FkProbe {
        constraint: "public.payroll_ticket_requests.payroll_ticket_requests_approval_fk",
        target: FkTarget::ApprovalRequest,
        statement: "UPDATE payroll_ticket_requests SET approval_request_id = $1::uuid WHERE tenant_id = $2 AND id = ( \
                    SELECT id FROM payroll_ticket_requests WHERE tenant_id = $2 AND approval_request_id IS NULL ORDER BY id LIMIT 1)",
    },
    FkProbe {
        constraint: "public.payroll_ticket_requests.payroll_ticket_requests_withdrawn_by_fk",
        target: FkTarget::Membership,
        statement: "UPDATE payroll_ticket_requests SET status = 'WITHDRAWN', withdrawn_at = now(), \
                    withdrawn_by_membership_id = $1::uuid, withdraw_reason = 'Synthetic reason' WHERE tenant_id = $2 AND id = ( \
                    SELECT id FROM payroll_ticket_requests WHERE tenant_id = $2 AND status = 'APPROVED' ORDER BY id LIMIT 1)",
    },
    FkProbe {
        constraint: "public.payroll_ticket_requests.payroll_ticket_requests_run_fk",
        target: FkTarget::PayrollRun,
        statement: "UPDATE payroll_ticket_requests SET pay_run_id = $1::uuid, pay_way = 'IN_RUN' WHERE tenant_id = $2 AND id = ( \
                    SELECT id FROM payroll_ticket_requests WHERE tenant_id = $2 AND status = 'APPROVED' ORDER BY id LIMIT 1)",
    },
    // T-0285: B's hour policy, and B's employee. The employee next to B's policy is one without a policy.
    FkProbe {
        constraint: "public.payroll_hour_policy_employees.payroll_hour_policy_employees_policy_fk",
        target: FkTarget::HourPolicy,
        statement: "INSERT INTO payroll_hour_policy_employees (tenant_id, policy_id, employee_id) \
                    SELECT $2, $1::uuid, e.id FROM employees e WHERE e.tenant_id = $2 AND $3::uuid IS NOT NULL \
                    AND NOT EXISTS (SELECT 1 FROM payroll_hour_policy_employees m WHERE m.employee_id = e.id) \
                    ORDER BY e.id LIMIT 1",
    },
    FkProbe {
        constraint: "public.payroll_hour_policy_employees.payroll_hour_policy_employees_employee_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO payroll_hour_policy_employees (tenant_id, policy_id, employee_id) \
                    SELECT $2, t.id, $1::uuid FROM payroll_hour_policies t WHERE t.tenant_id = $2 \
                    AND $3::uuid IS NOT NULL ORDER BY t.id LIMIT 1",
    },
    // T-0251 S1: calculation settings pointing at B's pay group.
    FkProbe {
        constraint: "public.payroll_calculation_settings.payroll_calculation_settings_pay_group_fk",
        target: FkTarget::PayGroup,
        statement: "INSERT INTO payroll_calculation_settings (tenant_id, pay_group_id, day_basis) \
                    SELECT $2, $1::uuid, 'DAYS_30' WHERE $3::uuid IS NOT NULL",
    },
    // T-0280 S3a: the setting of a pay item pointing at B's pay group.
    FkProbe {
        constraint: "public.payroll_item_settings.payroll_item_settings_pay_group_fk",
        target: FkTarget::PayGroup,
        statement: "INSERT INTO payroll_item_settings (tenant_id, pay_group_id, item_kind, item_code, calculation) \
                    SELECT $2, $1::uuid, 'ALLOWANCE', 'TRANSPORT', 'FIXED_AMOUNT' WHERE $3::uuid IS NOT NULL",
    },
    FkProbe {
        constraint: "public.payroll_runs.payroll_runs_created_by_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO payroll_runs (tenant_id, legal_entity_id, period_start, period_end, \
                    created_by_membership_id) \
                    SELECT $2, l.id, DATE '2032-01-01', DATE '2032-01-31', $1::uuid \
                    FROM legal_entities l WHERE l.tenant_id = $2 LIMIT 1",
    },
    FkProbe {
        constraint: "public.payroll_runs.payroll_runs_approval_fk",
        target: FkTarget::ApprovalRequest,
        statement: "UPDATE payroll_runs SET approval_request_id = $1::uuid WHERE tenant_id = $2 \
                    AND id = (SELECT id FROM payroll_runs WHERE tenant_id = $2 ORDER BY id LIMIT 1)",
    },
    FkProbe {
        constraint: "public.payroll_runs.payroll_runs_locked_by_fk",
        target: FkTarget::Membership,
        statement: "UPDATE payroll_runs SET locked_by_membership_id = $1::uuid WHERE tenant_id = $2 \
                    AND id = (SELECT id FROM payroll_runs WHERE tenant_id = $2 ORDER BY id LIMIT 1)",
    },
    FkProbe {
        constraint: "public.payroll_runs.payroll_runs_attendance_accepted_by_fk",
        target: FkTarget::Membership,
        statement: "UPDATE payroll_runs SET attendance_accepted_by_membership_id = $1::uuid, attendance_accepted_at = now(), \
                    attendance_accepted_people = 1, attendance_accepted_check = 'probe' WHERE tenant_id = $2 \
                    AND id = (SELECT id FROM payroll_runs WHERE tenant_id = $2 AND status = 'DRAFT' ORDER BY id LIMIT 1)",
    },
    FkProbe {
        constraint: "public.payroll_run_entries.payroll_run_entries_run_fk",
        target: FkTarget::PayrollRun,
        statement: "INSERT INTO payroll_run_entries (tenant_id, run_id, employee_id, kind, code, amount) \
                    SELECT $2, $1::uuid, e.id, 'ADDITION', 'BONUS', 100 FROM employees e WHERE e.tenant_id = $2 LIMIT 1",
    },
    FkProbe {
        constraint: "public.payroll_run_entries.payroll_run_entries_employee_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO payroll_run_entries (tenant_id, run_id, employee_id, kind, code, amount) \
                    SELECT $2, r.id, $1::uuid, 'ADDITION', 'BONUS', 100 FROM payroll_runs r WHERE r.tenant_id = $2 \
                    AND r.status = 'DRAFT' LIMIT 1",
    },
    FkProbe {
        constraint: "public.payroll_run_entries.payroll_run_entries_created_by_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO payroll_run_entries (tenant_id, run_id, employee_id, kind, code, amount, \
                    created_by_membership_id) \
                    SELECT $2, r.id, e.id, 'ADDITION', 'BONUS', 100, $1::uuid \
                    FROM payroll_runs r JOIN employees e ON e.tenant_id = r.tenant_id WHERE r.tenant_id = $2 \
                    AND r.status = 'DRAFT' LIMIT 1",
    },
    FkProbe {
        constraint: "public.payroll_run_notes.payroll_run_notes_run_fk",
        target: FkTarget::PayrollRun,
        statement: "INSERT INTO payroll_run_notes (tenant_id, run_id, employee_id, body, created_by_membership_id) \
                    SELECT $2, $1::uuid, e.id, 'probe', $3 FROM employees e WHERE e.tenant_id = $2 LIMIT 1",
    },
    FkProbe {
        constraint: "public.payroll_run_notes.payroll_run_notes_employee_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO payroll_run_notes (tenant_id, run_id, employee_id, body, created_by_membership_id) \
                    SELECT $2, r.id, $1::uuid, 'probe', $3 FROM payroll_runs r WHERE r.tenant_id = $2 LIMIT 1",
    },
    FkProbe {
        constraint: "public.payroll_run_notes.payroll_run_notes_created_by_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO payroll_run_notes (tenant_id, run_id, employee_id, body, created_by_membership_id) \
                    SELECT $2, r.id, e.id, 'probe', $1::uuid FROM payroll_runs r \
                    JOIN employees e ON e.tenant_id = r.tenant_id WHERE r.tenant_id = $2 LIMIT 1",
    },
    FkProbe {
        constraint: "public.payroll_run_notes.payroll_run_notes_updated_by_fk",
        target: FkTarget::Membership,
        statement: "UPDATE payroll_run_notes SET updated_by_membership_id = $1::uuid, updated_at = now() WHERE tenant_id = $2 \
                    AND id = (SELECT id FROM payroll_run_notes WHERE tenant_id = $2 ORDER BY id LIMIT 1)",
    },
    FkProbe {
        constraint: "public.payroll_late_joiners.payroll_late_joiners_run_fk",
        target: FkTarget::PayrollRun,
        statement: "INSERT INTO payroll_late_joiners (tenant_id, run_id, employee_id, month_start, decided_in_month, joined_on, decision, amount, items, \
                    employed_days, decided_by_membership_id) \
                    SELECT $2, $1::uuid, e.id, DATE '2025-01-01', DATE '2025-12-01', DATE '2025-01-01', 'PAY', 1, '[]', 1, $3 FROM employees e WHERE e.tenant_id = $2 LIMIT 1",
    },
    FkProbe {
        constraint: "public.payroll_late_joiners.payroll_late_joiners_employee_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO payroll_late_joiners (tenant_id, run_id, employee_id, month_start, decided_in_month, joined_on, decision, amount, items, \
                    employed_days, decided_by_membership_id) \
                    SELECT $2, r.id, $1::uuid, DATE '2025-02-01', DATE '2025-12-01', DATE '2025-02-01', 'PAY', 1, '[]', 1, $3 FROM payroll_runs r WHERE r.tenant_id = $2 LIMIT 1",
    },
    FkProbe {
        constraint: "public.payroll_late_joiners.payroll_late_joiners_settlement_fk",
        target: FkTarget::EosSettlement,
        statement: "INSERT INTO payroll_late_joiners (tenant_id, run_id, employee_id, month_start, decided_in_month, joined_on, decision, amount, items, \
                    employed_days, reason, settlement_id, settlement_entry_id, decided_by_membership_id) \
                    SELECT $2, r.id, e.id, DATE '2025-04-01', DATE '2025-12-01', DATE '2025-04-01', 'IN_SETTLEMENT', 1, '[]', 1, 'Synthetic reason', $1::uuid, \
                    gen_random_uuid(), $3 FROM payroll_runs r JOIN employees e ON e.tenant_id = r.tenant_id WHERE r.tenant_id = $2 LIMIT 1",
    },
    FkProbe {
        constraint: "public.payroll_late_joiners.payroll_late_joiners_decided_by_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO payroll_late_joiners (tenant_id, run_id, employee_id, month_start, decided_in_month, joined_on, decision, amount, items, \
                    employed_days, decided_by_membership_id) \
                    SELECT $2, r.id, e.id, DATE '2025-03-01', DATE '2025-12-01', DATE '2025-03-01', 'PAY', 1, '[]', 1, $1::uuid FROM payroll_runs r JOIN employees e ON e.tenant_id = r.tenant_id \
                    WHERE r.tenant_id = $2 LIMIT 1",
    },
    FkProbe {
        constraint: "public.payroll_late_joiners.payroll_late_joiners_taken_back_by_fk",
        target: FkTarget::Membership,
        statement: "UPDATE payroll_late_joiners SET taken_back_by_membership_id = $1::uuid, taken_back_at = now(), \
                    taken_back_reason = 'Synthetic probe' WHERE tenant_id = $2 \
                    AND id = (SELECT id FROM payroll_late_joiners WHERE tenant_id = $2 ORDER BY id LIMIT 1)",
    },
    FkProbe {
        constraint: "public.payroll_late_leave_left.payroll_late_leave_left_run_fk",
        target: FkTarget::PayrollRun,
        statement: "INSERT INTO payroll_late_leave_left (tenant_id, run_id, employee_id, days_x100, amount, facts_digest, reason, left_by_membership_id) \
                    SELECT $2, $1::uuid, e.id, 100, -100, repeat('a', 64), 'Synthetic reason', $3 FROM employees e WHERE e.tenant_id = $2 LIMIT 1",
    },
    FkProbe {
        constraint: "public.payroll_late_leave_left.payroll_late_leave_left_employee_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO payroll_late_leave_left (tenant_id, run_id, employee_id, days_x100, amount, facts_digest, reason, left_by_membership_id) \
                    SELECT $2, r.id, $1::uuid, 100, -100, repeat('a', 64), 'Synthetic reason', $3 FROM payroll_runs r WHERE r.tenant_id = $2 LIMIT 1",
    },
    // Of a run with no such row: the index of the standing one would answer before the key.
    FkProbe {
        constraint: "public.payroll_late_leave_left.payroll_late_leave_left_left_by_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO payroll_late_leave_left (tenant_id, run_id, employee_id, days_x100, amount, facts_digest, reason, left_by_membership_id) \
                    SELECT $2, r.id, e.id, 100, -100, repeat('a', 64), 'Synthetic reason', $1::uuid FROM payroll_runs r JOIN employees e ON e.tenant_id = r.tenant_id \
                    WHERE r.tenant_id = $2 AND NOT EXISTS (SELECT 1 FROM payroll_late_leave_left l \
                    WHERE l.tenant_id = r.tenant_id AND l.run_id = r.id) LIMIT 1",
    },
    FkProbe {
        constraint: "public.payroll_late_leave_left.payroll_late_leave_left_ended_by_fk",
        target: FkTarget::Membership,
        statement: "UPDATE payroll_late_leave_left SET ended_by_membership_id = $1::uuid, ended_at = now() WHERE tenant_id = $2 \
                    AND id = (SELECT id FROM payroll_late_leave_left WHERE tenant_id = $2 ORDER BY id LIMIT 1)",
    },
    FkProbe {
        constraint: "public.payroll_outside_payments.payroll_outside_payments_run_fk",
        target: FkTarget::PayrollRun,
        statement: "INSERT INTO payroll_outside_payments (tenant_id, run_id, employee_id, code, amount, paid_on, idempotency_key, recorded_by_membership_id) \
                    SELECT $2, $1::uuid, e.id, 'PROBE', 1, DATE '2026-01-31', gen_random_uuid(), $3 FROM payroll_runs r \
                    JOIN employees e ON e.tenant_id = r.tenant_id WHERE r.tenant_id = $2 LIMIT 1",
    },
    FkProbe {
        constraint: "public.payroll_outside_payments.payroll_outside_payments_employee_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO payroll_outside_payments (tenant_id, run_id, employee_id, code, amount, paid_on, idempotency_key, recorded_by_membership_id) \
                    SELECT $2, r.id, $1::uuid, 'PROBE', 1, DATE '2026-01-31', gen_random_uuid(), $3 FROM payroll_runs r \
                    JOIN employees e ON e.tenant_id = r.tenant_id WHERE r.tenant_id = $2 LIMIT 1",
    },
    FkProbe {
        constraint: "public.payroll_outside_payments.payroll_outside_payments_recorded_by_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO payroll_outside_payments (tenant_id, run_id, employee_id, code, amount, paid_on, idempotency_key, recorded_by_membership_id) \
                    SELECT $2, r.id, e.id, 'PROBE', 1, DATE '2026-01-31', gen_random_uuid(), $1::uuid FROM payroll_runs r \
                    JOIN employees e ON e.tenant_id = r.tenant_id WHERE r.tenant_id = $2 LIMIT 1",
    },
    FkProbe {
        constraint: "public.payroll_outside_payments.payroll_outside_payments_taken_back_by_fk",
        target: FkTarget::Membership,
        statement: "UPDATE payroll_outside_payments SET taken_back_by_membership_id = $1::uuid, taken_back_at = now(), \
                    taken_back_reason = 'Synthetic probe' WHERE tenant_id = $2 \
                    AND id = (SELECT id FROM payroll_outside_payments WHERE tenant_id = $2 ORDER BY id LIMIT 1)",
    },
    FkProbe {
        constraint: "public.payroll_run_entry_files.payroll_run_entry_files_run_fk",
        target: FkTarget::PayrollRun,
        statement: "INSERT INTO payroll_run_entry_files (tenant_id, run_id, saved_by_membership_id, saved, already_saved, refused) \
                    SELECT $2, $1::uuid, $3, 1, 0, 0",
    },
    FkProbe {
        constraint: "public.payroll_run_entry_files.payroll_run_entry_files_saved_by_fk",
        target: FkTarget::Membership,
        statement: "UPDATE payroll_run_entry_files SET saved_by_membership_id = $1::uuid WHERE tenant_id = $2",
    },
    FkProbe {
        constraint: "public.payroll_payslips.payroll_payslips_run_fk",
        target: FkTarget::PayrollRun,
        statement: "INSERT INTO payroll_payslips (tenant_id, run_id, employee_id, employee_code, days_in_period, \
                    employed_days, gross_amount, deduction_amount, net_amount, employer_contribution, lines, facts) \
                    SELECT $2, $1::uuid, e.id, 'P1', 31, 31, 0, 0, 0, 0, '[]', '{}' FROM employees e \
                    WHERE e.tenant_id = $2 LIMIT 1",
    },
    FkProbe {
        constraint: "public.payroll_payslips.payroll_payslips_employee_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO payroll_payslips (tenant_id, run_id, employee_id, employee_code, days_in_period, \
                    employed_days, gross_amount, deduction_amount, net_amount, employer_contribution, lines, facts) \
                    SELECT $2, r.id, $1::uuid, 'P1', 31, 31, 0, 0, 0, 0, '[]', '{}' FROM payroll_runs r \
                    WHERE r.tenant_id = $2 AND r.status = 'DRAFT' LIMIT 1",
    },
    // T-0150: a payment and its history. Each names the payslip by run + employee in one key.
    FkProbe {
        constraint: "public.payroll_salary_places.payroll_salary_places_payslip_fk",
        target: FkTarget::PayrollRun,
        statement: "INSERT INTO payroll_salary_places (tenant_id, run_id, employee_id, amount, state, paid_on, method, \
                    reference) SELECT $2, $1::uuid, e.id, 100, 'HANDED_OVER', DATE '2025-06-01', 'BANK_TRANSFER', \
                    'TRX-1' FROM employees e WHERE e.tenant_id = $2 ORDER BY e.id LIMIT 1",
    },
    // T-0150 slice 3: an own unpaid salary that would go with a run of another company.
    FkProbe {
        constraint: "public.payroll_salary_places.payroll_salary_places_home_fk",
        target: FkTarget::PayrollRun,
        statement: "INSERT INTO payroll_salary_places (tenant_id, run_id, employee_id, amount, state, home_run_id) \
                    SELECT $2, s.run_id, s.employee_id, s.net_amount, 'CARRIED', $1::uuid FROM payroll_payslips s \
                    JOIN payroll_runs r ON r.tenant_id = s.tenant_id AND r.id = s.run_id \
                    WHERE s.tenant_id = $2 AND s.net_amount > 0 AND r.payments_tracked AND $3::uuid IS NOT NULL \
                    AND NOT EXISTS (SELECT 1 FROM payroll_salary_places o WHERE o.tenant_id = s.tenant_id \
                    AND o.run_id = s.run_id AND o.employee_id = s.employee_id AND o.closed_at IS NULL) \
                    AND NOT EXISTS (SELECT 1 FROM payroll_transfer_people h WHERE h.tenant_id = s.tenant_id \
                    AND h.run_id = s.run_id AND h.employee_id = s.employee_id AND h.closed_at IS NULL) \
                    ORDER BY r.period_start, s.run_id, s.employee_id LIMIT 1",
    },
    // T-0261 (0177): an own unpaid salary said to be paid with a transfer of another company.
    FkProbe {
        constraint: "public.payroll_salary_places.payroll_salary_places_transfer_fk",
        target: FkTarget::PayrollTransfer,
        statement: "INSERT INTO payroll_salary_places (tenant_id, run_id, employee_id, amount, state, paid_on, method, transfer_id) \
                    SELECT $2, s.run_id, s.employee_id, s.net_amount, 'HANDED_OVER', DATE '2025-06-01', 'BANK_TRANSFER', $1::uuid \
                    FROM payroll_payslips s JOIN payroll_runs r ON r.tenant_id = s.tenant_id AND r.id = s.run_id \
                    WHERE s.tenant_id = $2 AND s.net_amount > 0 AND r.payments_tracked AND $3::uuid IS NOT NULL \
                    AND NOT EXISTS (SELECT 1 FROM payroll_salary_places o WHERE o.tenant_id = s.tenant_id \
                    AND o.run_id = s.run_id AND o.employee_id = s.employee_id AND o.closed_at IS NULL) \
                    AND NOT EXISTS (SELECT 1 FROM payroll_transfer_people h WHERE h.tenant_id = s.tenant_id \
                    AND h.run_id = s.run_id AND h.employee_id = s.employee_id AND h.closed_at IS NULL) \
                    ORDER BY r.period_start, s.run_id, s.employee_id LIMIT 1",
    },
    // T-0261: the run, the people and the salaries of a transfer are of its own company.
    FkProbe {
        constraint: "public.payroll_transfers.payroll_transfers_run_fk",
        target: FkTarget::PayrollRun,
        statement: "INSERT INTO payroll_transfers (tenant_id, number, run_id, way, state, recorded_singly, created_by_membership_id) \
                    VALUES ($2, 900001, $1::uuid, 'DIRECT', 'PREPARED', true, $3)",
    },
    FkProbe {
        constraint: "public.payroll_transfers.payroll_transfers_created_by_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO payroll_transfers (tenant_id, number, run_id, way, state, recorded_singly, created_by_membership_id) \
                    SELECT $2, 900001, r.id, 'DIRECT', 'PREPARED', true, $1::uuid FROM payroll_runs r \
                    WHERE r.tenant_id = $2 AND r.payments_tracked AND $3::uuid IS NOT NULL LIMIT 1",
    },
    FkProbe {
        constraint: "public.payroll_transfers.payroll_transfers_paid_by_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO payroll_transfers (tenant_id, number, run_id, way, state, recorded_singly, created_by_membership_id, \
                    paid_on, paid_at, paid_by_membership_id) \
                    SELECT $2, 900001, r.id, 'DIRECT', 'PAID', true, $3, DATE '2025-06-01', now(), $1::uuid FROM payroll_runs r \
                    WHERE r.tenant_id = $2 AND r.payments_tracked LIMIT 1",
    },
    // The prepared transfer of the fixture has nobody, so it can be cancelled.
    FkProbe {
        constraint: "public.payroll_transfers.payroll_transfers_cancelled_by_fk",
        target: FkTarget::Membership,
        statement: "UPDATE payroll_transfers SET state = 'CANCELLED', version = version + 1, cancelled_at = now(), \
                    cancel_reason = 'Synthetic probe', cancelled_by_membership_id = $1::uuid \
                    WHERE tenant_id = $2 AND number = 800001 AND $3::uuid IS NOT NULL",
    },
    FkProbe {
        constraint: "public.payroll_transfer_people.payroll_transfer_people_transfer_fk",
        target: FkTarget::PayrollTransfer,
        statement: "INSERT INTO payroll_transfer_people (tenant_id, transfer_id, run_id, employee_id, payslip_id, amount) \
                    SELECT $2, $1::uuid, s.run_id, s.employee_id, s.id, s.net_amount FROM payroll_payslips s \
                    WHERE s.tenant_id = $2 AND s.net_amount > 0 AND $3::uuid IS NOT NULL \
                    AND NOT EXISTS (SELECT 1 FROM payroll_transfer_people h WHERE h.tenant_id = s.tenant_id \
                    AND h.run_id = s.run_id AND h.employee_id = s.employee_id AND h.closed_at IS NULL) \
                    ORDER BY s.run_id, s.employee_id LIMIT 1",
    },
    FkProbe {
        constraint: "public.payroll_transfer_people.payroll_transfer_people_run_fk",
        target: FkTarget::PayrollRun,
        statement: "INSERT INTO payroll_transfer_people (tenant_id, transfer_id, run_id, employee_id, payslip_id, amount) \
                    SELECT $2, t.id, $1::uuid, e.id, gen_random_uuid(), 1 FROM payroll_transfers t \
                    JOIN employees e ON e.tenant_id = t.tenant_id WHERE t.tenant_id = $2 AND $3::uuid IS NOT NULL LIMIT 1",
    },
    FkProbe {
        constraint: "public.payroll_transfer_people.payroll_transfer_people_employee_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO payroll_transfer_people (tenant_id, transfer_id, run_id, employee_id, payslip_id, amount) \
                    SELECT $2, t.id, t.run_id, $1::uuid, gen_random_uuid(), 1 FROM payroll_transfers t \
                    WHERE t.tenant_id = $2 AND $3::uuid IS NOT NULL LIMIT 1",
    },
    FkProbe {
        constraint: "public.payroll_payment_events.payroll_payment_events_place_fk",
        target: FkTarget::PayrollRun,
        statement: "INSERT INTO payroll_payment_events (tenant_id, place_id, run_id, employee_id, seq, kind, \
                    by_membership_id) SELECT $2, s.id, $1::uuid, s.employee_id, 1, 'NOT_RECEIVED', $3 \
                    FROM payroll_salary_places s WHERE s.tenant_id = $2 ORDER BY s.id LIMIT 1",
    },
    FkProbe {
        constraint: "public.payroll_payment_events.payroll_payment_events_by_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO payroll_payment_events (tenant_id, place_id, run_id, employee_id, seq, kind, \
                    by_membership_id) SELECT $2, s.id, s.run_id, s.employee_id, 99, 'NOT_RECEIVED', $1::uuid \
                    FROM payroll_salary_places s WHERE s.tenant_id = $2 ORDER BY s.id LIMIT 1",
    },
    // T-0244 S7 (0098): an exclusion points at a payslip and a hold of the same company; a hold at an employee and
    // members of the same company. One open hold per employee, so the probes take somebody without one; A's own
    // payslip without an exclusion takes the hold probe.
    FkProbe {
        constraint: "public.payroll_run_exclusions.payroll_run_exclusions_payslip_fk",
        target: FkTarget::PayrollRun,
        statement: "INSERT INTO payroll_run_exclusions (tenant_id, run_id, employee_id, reason_code) \
                    SELECT $2, $1::uuid, e.id, 'NO_CONTRACT' FROM employees e WHERE e.tenant_id = $2 \
                    ORDER BY e.id LIMIT 1",
    },
    FkProbe {
        constraint: "public.payroll_run_exclusions.payroll_run_exclusions_hold_fk",
        target: FkTarget::SalaryHold,
        statement: "INSERT INTO payroll_run_exclusions (tenant_id, run_id, employee_id, reason_code, hold_id) \
                    SELECT $2, s.run_id, s.employee_id, 'SALARY_HELD', $1::uuid FROM payroll_payslips s \
                    WHERE s.tenant_id = $2 AND NOT EXISTS (SELECT 1 FROM payroll_run_exclusions x \
                    WHERE x.tenant_id = s.tenant_id AND x.run_id = s.run_id AND x.employee_id = s.employee_id) \
                    ORDER BY s.run_id, s.employee_id LIMIT 1",
    },
    // T-0244 S5 safeguards (0105): an item of a run, of an employee, or closed by a member of another company. The
    // closing probe takes the own open PENALTY row of the fixture (a closed row never changes).
    FkProbe {
        constraint: "public.payroll_skip_items.payroll_skip_items_run_fk",
        target: FkTarget::PayrollRun,
        statement: "INSERT INTO payroll_skip_items (tenant_id, run_id, skipped_at, kind, item_id, employee_id, amount) \
                    SELECT $2, $1::uuid, now(), 'PENALTY', gen_random_uuid(), e.id, 100 FROM employees e \
                    WHERE e.tenant_id = $2 AND $3::uuid IS NOT NULL ORDER BY e.id LIMIT 1",
    },
    FkProbe {
        constraint: "public.payroll_skip_items.payroll_skip_items_employee_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO payroll_skip_items (tenant_id, run_id, skipped_at, kind, item_id, employee_id, amount) \
                    SELECT $2, r.id, now(), 'PENALTY', gen_random_uuid(), $1::uuid, 100 FROM payroll_runs r \
                    WHERE r.tenant_id = $2 AND $3::uuid IS NOT NULL ORDER BY r.id LIMIT 1",
    },
    FkProbe {
        constraint: "public.payroll_skip_items.payroll_skip_items_decided_by_fk",
        target: FkTarget::Membership,
        statement: "UPDATE payroll_skip_items SET outcome = 'CANCELLED', outcome_reason = 'Synthetic probe reason', \
                    decided_at = now(), decided_by_membership_id = $1::uuid WHERE tenant_id = $2 AND $3::uuid IS NOT NULL \
                    AND id = (SELECT id FROM payroll_skip_items WHERE tenant_id = $2 AND outcome IS NULL \
                    AND kind = 'PENALTY' ORDER BY id LIMIT 1)",
    },
    FkProbe {
        constraint: "public.payroll_salary_holds.payroll_salary_holds_employee_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO payroll_salary_holds (tenant_id, employee_id, from_month, reason_code, document_reference, \
                    share_bp, debt_kind, reason, created_by_membership_id) \
                    VALUES ($2, $1::uuid, DATE '2026-01-01', 'COURT_ORDER', 'probe', 2500, 'OTHER', 'Synthetic probe reason', \
                    $3)",
    },
    FkProbe {
        constraint: "public.payroll_salary_holds.payroll_salary_holds_created_by_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO payroll_salary_holds (tenant_id, employee_id, from_month, reason_code, document_reference, \
                    share_bp, debt_kind, reason, created_by_membership_id) \
                    SELECT $2, e.id, DATE '2026-01-01', 'COURT_ORDER', 'probe', 2500, 'OTHER', 'Synthetic probe reason', \
                    $1::uuid \
                    FROM employees e WHERE e.tenant_id = $2 AND NOT EXISTS (SELECT 1 FROM payroll_salary_holds h \
                    WHERE h.tenant_id = e.tenant_id AND h.employee_id = e.id AND h.released_at IS NULL) \
                    ORDER BY e.id LIMIT 1",
    },
    FkProbe {
        constraint: "public.payroll_salary_holds.payroll_salary_holds_released_by_fk",
        target: FkTarget::Membership,
        // A plain release names its last month (0108).
        statement: "UPDATE payroll_salary_holds SET released_at = now(), released_by_membership_id = $1::uuid, \
                    release_reason = 'Synthetic probe reason', to_month = DATE '2026-01-01' WHERE tenant_id = $2 \
                    AND id = (SELECT id FROM payroll_salary_holds WHERE tenant_id = $2 \
                    AND released_at IS NULL ORDER BY id LIMIT 1)",
    },
    // T-0229: one decision in force per employee, so the probes take somebody without one.
    FkProbe {
        constraint: "public.payroll_court_decisions.payroll_court_decisions_employee_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO payroll_court_decisions (tenant_id, employee_id, reference, decided_on, share_bp, \
                    created_by_membership_id) VALUES ($2, $1::uuid, 'probe', DATE '2026-01-01', 6000, $3)",
    },
    FkProbe {
        constraint: "public.payroll_court_decisions.payroll_court_decisions_created_by_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO payroll_court_decisions (tenant_id, employee_id, reference, decided_on, share_bp, \
                    created_by_membership_id) SELECT $2, e.id, 'probe', DATE '2026-01-01', 6000, $1::uuid \
                    FROM employees e WHERE e.tenant_id = $2 AND NOT EXISTS (SELECT 1 FROM payroll_court_decisions d \
                    WHERE d.tenant_id = e.tenant_id AND d.employee_id = e.id AND d.ended_at IS NULL) \
                    ORDER BY e.id LIMIT 1",
    },
    FkProbe {
        constraint: "public.payroll_court_decisions.payroll_court_decisions_ended_by_fk",
        target: FkTarget::Membership,
        statement: "UPDATE payroll_court_decisions SET ended_at = now(), ended_by_membership_id = $1::uuid \
                    WHERE tenant_id = $2 AND id = (SELECT id FROM payroll_court_decisions WHERE tenant_id = $2 \
                    AND ended_at IS NULL ORDER BY id LIMIT 1)",
    },
    FkProbe {
        constraint: "public.payroll_difference_consents.payroll_difference_consents_employee_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO payroll_difference_consents (tenant_id, employee_id, month, amount, difference_ids, \
                    created_by_membership_id) VALUES ($2, $1::uuid, DATE '2026-01-01', -100, ARRAY[$2::uuid], $3)",
    },
    FkProbe {
        constraint: "public.payroll_difference_consents.payroll_difference_consents_created_by_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO payroll_difference_consents (tenant_id, employee_id, month, amount, difference_ids, \
                    created_by_membership_id) SELECT $2, e.id, DATE '2026-01-01', -100, ARRAY[e.id], $1::uuid \
                    FROM employees e WHERE e.tenant_id = $2 ORDER BY e.id LIMIT 1",
    },
    // T-0203: the correction of a payslip. Its run and employee are one key; A's own payslip is made beside
    // the probe of the other key.
    FkProbe {
        constraint: "public.payroll_payslip_corrections.payroll_payslip_corrections_payslip_fk",
        target: FkTarget::PayrollRun,
        statement: "INSERT INTO payroll_payslip_corrections (tenant_id, run_id, employee_id, seq, wrong_lines, \
                    right_lines, net_difference, employer_difference, reason, created_by_membership_id) \
                    SELECT $2, $1::uuid, e.id, 1, '[]', '[]', 100, 0, 'Synthetic reason', $3 FROM employees e \
                    WHERE e.tenant_id = $2 ORDER BY e.id LIMIT 1",
    },
    FkProbe {
        constraint: "public.payroll_payslip_corrections.payroll_payslip_corrections_created_by_fk",
        target: FkTarget::Membership,
        statement: "WITH s AS (INSERT INTO payroll_payslips (tenant_id, run_id, employee_id, employee_code, \
                    days_in_period, employed_days, gross_amount, deduction_amount, net_amount, employer_contribution, \
                    lines, facts) SELECT $2, r.id, e.id, 'P1', 31, 31, 0, 0, 0, 0, '[]', '{}' FROM payroll_runs r \
                    JOIN employees e ON e.tenant_id = r.tenant_id WHERE r.tenant_id = $2 AND r.status = 'DRAFT' \
                    AND NOT EXISTS (SELECT 1 FROM payroll_payslips x WHERE x.run_id = r.id AND x.employee_id = e.id) \
                    ORDER BY r.id, e.id LIMIT 1 RETURNING tenant_id, run_id, employee_id) \
                    INSERT INTO payroll_payslip_corrections (tenant_id, run_id, employee_id, seq, wrong_lines, \
                    right_lines, net_difference, employer_difference, reason, created_by_membership_id) \
                    SELECT tenant_id, run_id, employee_id, 1, '[]', '[]', 100, 0, 'Synthetic reason', $1::uuid FROM s",
    },
    // T-0280 S7: the salary change that left the difference.
    FkProbe {
        constraint: "public.payroll_payslip_corrections.payroll_payslip_corrections_pay_change_fk",
        target: FkTarget::ContractPayChange,
        statement: "WITH s AS (INSERT INTO payroll_payslips (tenant_id, run_id, employee_id, employee_code, \
                    days_in_period, employed_days, gross_amount, deduction_amount, net_amount, employer_contribution, \
                    lines, facts) SELECT $2, r.id, e.id, 'P1', 31, 31, 0, 0, 0, 0, '[]', '{}' FROM payroll_runs r \
                    JOIN employees e ON e.tenant_id = r.tenant_id WHERE r.tenant_id = $2 AND r.status = 'DRAFT' \
                    AND NOT EXISTS (SELECT 1 FROM payroll_payslips x WHERE x.run_id = r.id AND x.employee_id = e.id) \
                    ORDER BY r.id, e.id LIMIT 1 RETURNING tenant_id, run_id, employee_id) \
                    INSERT INTO payroll_payslip_corrections (tenant_id, run_id, employee_id, seq, wrong_lines, \
                    right_lines, net_difference, employer_difference, reason, created_by_membership_id, \
                    contract_pay_change_id, salary_parts) \
                    SELECT tenant_id, run_id, employee_id, 1, '[]', '[]', 100, 0, 'Synthetic reason', $3, $1::uuid, '[]' FROM s",
    },
    // T-0244 S2: the copy of a payslip points at its run.
    FkProbe {
        constraint: "public.payroll_reopened_payslips.payroll_reopened_payslips_run_fk",
        target: FkTarget::PayrollRun,
        statement: "INSERT INTO payroll_reopened_payslips (tenant_id, run_id, reopen_count, employee_id, employee_code, \
                    gross_amount, deduction_amount, net_amount, employer_contribution, lines, facts, locked_at) \
                    SELECT $2, $1::uuid, 1, e.id, 'P1', 0, 0, 0, 0, '[]', '{}', now() FROM employees e \
                    WHERE e.tenant_id = $2 ORDER BY e.id LIMIT 1",
    },
    // T-0200: the employee file.
    FkProbe {
        constraint: "public.employees.employees_work_location_fk",
        target: FkTarget::WorkLocation,
        statement: "UPDATE employees SET work_location_id = $1::uuid WHERE tenant_id = $2 \
                    AND id = (SELECT id FROM employees WHERE tenant_id = $2 ORDER BY id LIMIT 1)",
    },
    // T-0249 S1 (0086): a business unit's manager; an employee's and a change's business unit and grade.
    FkProbe {
        constraint: "public.business_units.business_units_manager_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO business_units (tenant_id, name_ar, name_en, manager_employee_id) \
                    VALUES ($2, 'وحدة', 'probe', $1::uuid)",
    },
    FkProbe {
        constraint: "public.employees.employees_business_unit_fk",
        target: FkTarget::BusinessUnit,
        statement: "UPDATE employees SET business_unit_id = $1::uuid WHERE tenant_id = $2 \
                    AND id = (SELECT id FROM employees WHERE tenant_id = $2 ORDER BY id LIMIT 1)",
    },
    FkProbe {
        constraint: "public.employees.employees_grade_fk",
        target: FkTarget::Grade,
        statement: "UPDATE employees SET grade_id = $1::uuid WHERE tenant_id = $2 \
                    AND id = (SELECT id FROM employees WHERE tenant_id = $2 ORDER BY id LIMIT 1)",
    },
    FkProbe {
        constraint: "public.employment_changes.employment_changes_business_unit_fk",
        target: FkTarget::BusinessUnit,
        statement: "INSERT INTO employment_changes (tenant_id, employee_id, effective_date, reason, fields, \
                    business_unit_id, requested_by_membership_id) SELECT $2, e.id, DATE '2027-01-01', 'probe', \
                    '{BUSINESS_UNIT}', $1::uuid, $3 FROM employees e WHERE e.tenant_id = $2 LIMIT 1",
    },
    FkProbe {
        constraint: "public.employment_changes.employment_changes_grade_fk",
        target: FkTarget::Grade,
        statement: "INSERT INTO employment_changes (tenant_id, employee_id, effective_date, reason, fields, grade_id, \
                    requested_by_membership_id) SELECT $2, e.id, DATE '2027-01-01', 'probe', '{GRADE}', $1::uuid, $3 \
                    FROM employees e WHERE e.tenant_id = $2 LIMIT 1",
    },
    // T-0249 S2 (0089): an area's manager; a work location's area.
    FkProbe {
        constraint: "public.areas.areas_manager_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO areas (tenant_id, name_ar, name_en, country, manager_employee_id) \
                    VALUES ($2, 'منطقة', 'probe', 'SAU', $1::uuid)",
    },
    FkProbe {
        constraint: "public.work_locations.work_locations_area_fk",
        target: FkTarget::Area,
        statement: "UPDATE work_locations SET area_id = $1::uuid WHERE tenant_id = $2 \
                    AND id = (SELECT id FROM work_locations WHERE tenant_id = $2 ORDER BY id LIMIT 1)",
    },
    // T-0238 (0069): the value of a company field belongs to an employee and a field of the same company.
    FkProbe {
        constraint: "public.employee_field_values.employee_field_values_employee_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO employee_field_values (tenant_id, employee_id, field_id, value) \
                    SELECT $2, $1::uuid, d.id, 'true'::jsonb FROM employee_field_definitions d \
                    WHERE d.tenant_id = $2 ORDER BY d.id LIMIT 1",
    },
    FkProbe {
        constraint: "public.employee_field_values.employee_field_values_field_fk",
        target: FkTarget::CustomField,
        statement: "INSERT INTO employee_field_values (tenant_id, employee_id, field_id, value) \
                    SELECT $2, e.id, $1::uuid, 'true'::jsonb FROM employees e \
                    WHERE e.tenant_id = $2 ORDER BY e.id LIMIT 1",
    },
    // T-0239 (0070): a saved view belongs to a member of the same company.
    FkProbe {
        constraint: "public.employee_list_views.employee_list_views_owner_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO employee_list_views (tenant_id, owner_membership_id, name) \
                    VALUES ($2, $1::uuid, 'probe')",
    },
    FkProbe {
        constraint: "public.employee_private_details.employee_private_details_employee_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO employee_private_details (tenant_id, employee_id) VALUES ($2, $1::uuid)",
    },
    FkProbe {
        constraint: "public.employee_emergency_contacts.employee_emergency_contacts_employee_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO employee_emergency_contacts (tenant_id, employee_id, call_order, relationship) VALUES ($2, $1::uuid, 1, 'SIBLING')",
    },
    // T-0264 S1 (0090): the pre-hire space and its papers; `employee_id` is only UPDATE-able (A's seeded space).
    FkProbe {
        constraint: "public.prehire_spaces.prehire_spaces_draft_fk",
        target: FkTarget::EmployeeDraft,
        statement: "INSERT INTO prehire_spaces (tenant_id, draft_id, sections, created_by_membership_id) \
                    VALUES ($2, $1::uuid, '{PERSONAL}', $3)",
    },
    FkProbe {
        constraint: "public.prehire_spaces.prehire_spaces_created_by_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO prehire_spaces (tenant_id, sections, created_by_membership_id) \
                    VALUES ($2, '{PERSONAL}', $1::uuid)",
    },
    FkProbe {
        constraint: "public.prehire_spaces.prehire_spaces_employee_fk",
        target: FkTarget::Employee,
        statement: "UPDATE prehire_spaces SET employee_id = $1::uuid WHERE tenant_id = $2",
    },
    FkProbe {
        constraint: "public.prehire_space_papers.prehire_space_papers_space_fk",
        target: FkTarget::PrehireSpace,
        statement: "INSERT INTO prehire_space_papers (tenant_id, space_id, name_ar, name_en, required, sort_order) \
                    VALUES ($2, $1::uuid, 'probe', 'probe', true, 1)",
    },
    FkProbe {
        constraint: "public.user_invites.user_invites_prehire_space_fk",
        target: FkTarget::PrehireSpace,
        statement: "INSERT INTO user_invites (tenant_id, email, role_codes, token_hash, expires_at, invited_by_membership_id, \
                    kind, prehire_space_id) \
                    VALUES ($2, 'probe@example.test', '{}', sha256(convert_to($1, 'UTF8')), \
                            clock_timestamp() + interval '1 hour', $3, 'prehire', $1::uuid)",
    },
    FkProbe {
        constraint: "public.employee_drafts.employee_drafts_created_by_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO employee_drafts (tenant_id, created_by_membership_id) VALUES ($2, $1::uuid)",
    },
    FkProbe {
        constraint: "public.employee_dependants.employee_dependants_employee_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO employee_dependants (tenant_id, employee_id, relationship, purposes) VALUES ($2, $1::uuid, 'SON', '{MEDICAL_INSURANCE}')",
    },
    FkProbe {
        constraint: "public.employee_qualifications.employee_qualifications_employee_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO employee_qualifications (tenant_id, employee_id, level, subject) VALUES ($2, $1::uuid, 'BACHELOR', 'probe')",
    },
    FkProbe {
        constraint: "public.employment_changes.employment_changes_employee_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO employment_changes (tenant_id, employee_id, effective_date, reason, fields, \
                    requested_by_membership_id) VALUES ($2, $1::uuid, DATE '2027-01-01', 'probe', '{MANAGER}', $3)",
    },
    FkProbe {
        constraint: "public.employment_changes.employment_changes_org_unit_fk",
        target: FkTarget::OrgUnit,
        statement: "INSERT INTO employment_changes (tenant_id, employee_id, effective_date, reason, fields, org_unit_id, \
                    requested_by_membership_id) SELECT $2, e.id, DATE '2027-01-01', 'probe', '{ORG_UNIT}', $1::uuid, $3 \
                    FROM employees e WHERE e.tenant_id = $2 LIMIT 1",
    },
    FkProbe {
        constraint: "public.employment_changes.employment_changes_position_fk",
        target: FkTarget::Position,
        statement: "INSERT INTO employment_changes (tenant_id, employee_id, effective_date, reason, fields, position_id, \
                    requested_by_membership_id) SELECT $2, e.id, DATE '2027-01-01', 'probe', '{POSITION}', $1::uuid, $3 \
                    FROM employees e WHERE e.tenant_id = $2 LIMIT 1",
    },
    FkProbe {
        constraint: "public.employment_changes.employment_changes_manager_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO employment_changes (tenant_id, employee_id, effective_date, reason, fields, manager_id, \
                    requested_by_membership_id) SELECT $2, e.id, DATE '2027-01-01', 'probe', '{MANAGER}', $1::uuid, $3 \
                    FROM employees e WHERE e.tenant_id = $2 LIMIT 1",
    },
    FkProbe {
        constraint: "public.employment_changes.employment_changes_work_location_fk",
        target: FkTarget::WorkLocation,
        statement: "INSERT INTO employment_changes (tenant_id, employee_id, effective_date, reason, fields, work_location_id, \
                    requested_by_membership_id) SELECT $2, e.id, DATE '2027-01-01', 'probe', '{WORK_LOCATION}', $1::uuid, $3 \
                    FROM employees e WHERE e.tenant_id = $2 LIMIT 1",
    },
    FkProbe {
        constraint: "public.employment_changes.employment_changes_requested_by_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO employment_changes (tenant_id, employee_id, effective_date, reason, fields, \
                    requested_by_membership_id) SELECT $2, e.id, DATE '2027-01-01', 'probe', '{MANAGER}', $1::uuid \
                    FROM employees e WHERE e.tenant_id = $2 LIMIT 1",
    },
    // Only UPDATE-able: cancels A's own waiting change.
    FkProbe {
        constraint: "public.employment_changes.employment_changes_cancelled_by_fk",
        target: FkTarget::Membership,
        statement: "UPDATE employment_changes SET status = 'CANCELLED', cancelled_at = now(), \
                    cancelled_by_membership_id = $1::uuid WHERE tenant_id = $2 AND status = 'SCHEDULED'",
    },
    FkProbe {
        constraint: "public.employment_events.employment_events_change_fk",
        target: FkTarget::EmploymentChange,
        statement: "INSERT INTO employment_events (tenant_id, employee_id, event_type, effective_date, reason, \
                    employment_change_id) SELECT $2, e.id, 'TRANSFER', DATE '2026-01-01', 'probe', $1::uuid \
                    FROM employees e WHERE e.tenant_id = $2 LIMIT 1",
    },
    FkProbe {
        constraint: "public.employment_events.employment_events_tenant_id_employee_id_fkey",
        target: FkTarget::Employee,
        statement: "INSERT INTO employment_events (tenant_id, employee_id, event_type, effective_date) \
                    VALUES ($2, $1::uuid, 'HIRE', DATE '2026-01-01')",
    },
    FkProbe {
        constraint: "public.identity_documents.identity_documents_tenant_id_employee_id_fkey",
        target: FkTarget::Employee,
        statement: "INSERT INTO identity_documents (tenant_id, employee_id, document_type) VALUES ($2, $1::uuid, 'PASSPORT')",
    },
    // T-0171: the head column is only UPDATE-able.
    FkProbe {
        constraint: "public.org_units.org_units_head_employee_fk",
        target: FkTarget::Employee,
        statement: "UPDATE org_units SET head_employee_id = $1::uuid, head_since = DATE '2026-01-01' WHERE tenant_id = $2 \
                    AND id = (SELECT id FROM org_units WHERE tenant_id = $2 ORDER BY id LIMIT 1)",
    },
    // T-0236 (0067): the manager of a work location is only UPDATE-able too.
    FkProbe {
        constraint: "public.work_locations.work_locations_head_employee_fk",
        target: FkTarget::Employee,
        statement: "UPDATE work_locations SET head_employee_id = $1::uuid, head_since = DATE '2026-01-01' WHERE tenant_id = $2 \
                    AND id = (SELECT id FROM work_locations WHERE tenant_id = $2 ORDER BY id LIMIT 1)",
    },
    FkProbe {
        constraint: "public.org_units.org_units_tenant_id_parent_id_fkey",
        target: FkTarget::OrgUnit,
        statement: "INSERT INTO org_units (tenant_id, name_ar, name_en, parent_id) VALUES ($2, 'وحدة', 'probe', $1::uuid)",
    },
    FkProbe {
        constraint: "public.demo_notes.demo_notes_tenant_id_author_membership_id_fkey",
        target: FkTarget::Membership,
        statement: "INSERT INTO demo_notes (tenant_id, author_membership_id, body) VALUES ($2, $1::uuid, 'probe')",
    },
    FkProbe {
        constraint: "public.async_operations.async_operations_job_fk",
        target: FkTarget::Job,
        statement: "INSERT INTO async_operations (tenant_id, kind, idempotency_key, subject_id, \
                    requested_by_membership_id, job_id) \
                    VALUES ($2, 'demo.echo', gen_random_uuid(), gen_random_uuid(), $3, $1::uuid)",
    },
    FkProbe {
        constraint: "public.async_operations.async_operations_requested_by_fk",
        target: FkTarget::Membership,
        statement: "WITH j AS (INSERT INTO jobs (tenant_id, kind) VALUES ($2, 'demo.echo') RETURNING id) \
                    INSERT INTO async_operations (tenant_id, kind, idempotency_key, subject_id, \
                    requested_by_membership_id, job_id) \
                    SELECT $2, 'demo.echo', gen_random_uuid(), gen_random_uuid(), $1::uuid, j.id FROM j",
    },
    FkProbe {
        constraint: "public.job_external_actions.job_external_actions_tenant_id_job_id_fkey",
        target: FkTarget::Job,
        statement: "INSERT INTO job_external_actions (tenant_id, action_request_id, attempt, job_id) \
                    VALUES ($2, gen_random_uuid(), 1, $1::uuid)",
    },
    FkProbe {
        constraint: "public.job_schedules.job_schedules_tenant_id_next_job_id_fkey",
        target: FkTarget::Job,
        statement: "INSERT INTO job_schedules (tenant_id, name, kind, cron, next_job_id) \
                    VALUES ($2, 'qa.probe', 'demo.echo', '0 3 * * *', $1::uuid)",
    },
    FkProbe {
        constraint: "public.membership_roles.membership_roles_tenant_id_membership_id_fkey",
        target: FkTarget::Membership,
        statement: "INSERT INTO membership_roles (tenant_id, membership_id, role_code) VALUES ($2, $1::uuid, 'owner')",
    },
    FkProbe {
        constraint: "public.membership_roles.membership_roles_role",
        target: FkTarget::RoleId,
        statement: "INSERT INTO membership_roles (tenant_id, membership_id, role_code, role_id) \
                    VALUES ($2, $3, 'owner', $1::uuid)",
    },
    FkProbe {
        constraint: "public.membership_roles.membership_roles_role_code",
        target: FkTarget::RoleCode,
        statement: "INSERT INTO membership_roles (tenant_id, membership_id, role_code) VALUES ($2, $3, $1)",
    },
    FkProbe {
        constraint: "public.membership_roles.membership_roles_scope_legal_entity_fk",
        target: FkTarget::LegalEntity,
        statement: "INSERT INTO membership_roles (tenant_id, membership_id, role_code, scope, scope_legal_entity_id) \
                    VALUES ($2, $3, 'owner', 'LEGAL_ENTITY', $1::uuid)",
    },
    // T-0145: ORG_UNIT assignment scope and the creator of a custom role.
    FkProbe {
        constraint: "public.membership_roles.membership_roles_scope_org_unit_fk",
        target: FkTarget::OrgUnit,
        statement: "INSERT INTO membership_roles (tenant_id, membership_id, role_code, scope, scope_org_unit_id) \
                    VALUES ($2, $3, 'owner', 'ORG_UNIT', $1::uuid)",
    },
    FkProbe {
        constraint: "public.roles.roles_created_by_membership_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO roles (tenant_id, code, name_ar, name_en, created_by_membership_id) \
                    VALUES ($2, 'qa_probe_role', 'دور', 'probe', $1::uuid)",
    },
    FkProbe {
        constraint: "public.role_permissions.role_permissions_tenant_id_role_id_fkey",
        target: FkTarget::RoleId,
        statement: "INSERT INTO role_permissions (tenant_id, role_id, permission_code) VALUES ($2, $1::uuid, 'qa.isolation.read')",
    },
    FkProbe {
        constraint: "public.user_invites.user_invites_inviter_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO user_invites (tenant_id, email, role_codes, token_hash, expires_at, invited_by_membership_id) \
                    VALUES ($2, 'probe@example.test', ARRAY['owner'], sha256(convert_to($1, 'UTF8')), \
                            clock_timestamp() + interval '1 hour', $1::uuid)",
    },
    // T-0122 loans + end of service (A's own seeded employee / loan next to the attacked FK; the
    // columns that are only UPDATE-able are probed with an UPDATE of A's rows).
    FkProbe {
        constraint: "public.loans.loans_employee_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO loans (tenant_id, employee_id, kind, principal, installment_count, first_month) \
                    VALUES ($2, $1::uuid, 'LOAN', 1000, 1, DATE '2027-01-01')",
    },
    FkProbe {
        constraint: "public.loans.loans_loan_type_fk",
        target: FkTarget::LoanType,
        statement: "INSERT INTO loans (tenant_id, employee_id, kind, principal, installment_count, first_month, \
                    loan_type_id) \
                    SELECT $2, e.id, 'LOAN', 1000, 1, DATE '2027-01-01', $1::uuid FROM employees e \
                    WHERE e.tenant_id = $2 LIMIT 1",
    },
    FkProbe {
        constraint: "public.loans.loans_payout_run_fk",
        target: FkTarget::PayrollRun,
        statement: "UPDATE loans SET status = 'ACTIVE', decided_at = now(), payout_way = 'IN_RUN', \
                    payout_run_id = $1::uuid WHERE tenant_id = $2 \
                    AND id = (SELECT id FROM loans WHERE tenant_id = $2 AND status = 'PENDING' ORDER BY id LIMIT 1)",
    },
    FkProbe {
        constraint: "public.loan_types.loan_types_created_by_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO loan_types (tenant_id, kind, name_ar, name_en, created_by_membership_id) \
                    VALUES ($2, 'LOAN', 'probe', 'probe', $1::uuid)",
    },
    FkProbe {
        constraint: "public.loan_entity_policies.loan_entity_policies_entity_fk",
        target: FkTarget::LegalEntity,
        statement: "INSERT INTO loan_entity_policies (tenant_id, legal_entity_id, one_active) VALUES ($2, $1::uuid, true)",
    },
    FkProbe {
        constraint: "public.loan_type_entities.loan_type_entities_entity_fk",
        target: FkTarget::LegalEntity,
        statement: "INSERT INTO loan_type_entities (tenant_id, loan_type_id, legal_entity_id, stopped) \
                    SELECT $2, id, $1::uuid, false FROM loan_types WHERE tenant_id = $2 LIMIT 1",
    },
    FkProbe {
        constraint: "public.loan_type_entities.loan_type_entities_type_fk",
        target: FkTarget::LoanType,
        statement: "INSERT INTO loan_type_entities (tenant_id, loan_type_id, legal_entity_id, stopped) \
                    SELECT $2, $1::uuid, id, false FROM legal_entities WHERE tenant_id = $2 LIMIT 1",
    },
    FkProbe {
        constraint: "public.loans.loans_requested_by_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO loans (tenant_id, employee_id, kind, principal, installment_count, first_month, \
                    requested_by_membership_id) \
                    SELECT $2, e.id, 'LOAN', 1000, 1, DATE '2027-01-01', $1::uuid FROM employees e \
                    WHERE e.tenant_id = $2 LIMIT 1",
    },
    FkProbe {
        constraint: "public.loans.loans_approval_fk",
        target: FkTarget::ApprovalRequest,
        statement: "UPDATE loans SET approval_request_id = $1::uuid WHERE tenant_id = $2 \
                    AND id = (SELECT id FROM loans WHERE tenant_id = $2 ORDER BY id LIMIT 1)",
    },
    FkProbe {
        constraint: "public.loan_installments.loan_installments_loan_fk",
        target: FkTarget::Loan,
        statement: "INSERT INTO loan_installments (tenant_id, loan_id, seq, due_month, amount) \
                    VALUES ($2, $1::uuid, 99, DATE '2027-01-01', 1000)",
    },
    FkProbe {
        constraint: "public.loan_installments.loan_installments_run_fk",
        target: FkTarget::PayrollRun,
        statement: "UPDATE loan_installments SET payroll_run_id = $1::uuid WHERE tenant_id = $2 \
                    AND id = (SELECT id FROM loan_installments WHERE tenant_id = $2 AND status = 'SCHEDULED' \
                    ORDER BY id LIMIT 1)",
    },
    // T-0154 loans lifecycle. A change request probe creates its own fresh loan of A (one PENDING
    // request per loan), the payment column is probed by settling one of A's open installments.
    FkProbe {
        constraint: "public.loans.loans_disbursed_by_fk",
        target: FkTarget::Membership,
        statement: "UPDATE loans SET disbursed_by_membership_id = $1::uuid WHERE tenant_id = $2 \
                    AND id = (SELECT id FROM loans WHERE tenant_id = $2 AND disbursed_on IS NULL ORDER BY id LIMIT 1)",
    },
    FkProbe {
        constraint: "public.loan_installments.loan_installments_payment_fk",
        target: FkTarget::LoanPayment,
        statement: "UPDATE loan_installments SET status = 'SETTLED', closed_at = now(), payment_id = $1::uuid \
                    WHERE tenant_id = $2 AND id = (SELECT id FROM loan_installments WHERE tenant_id = $2 \
                    AND status = 'SCHEDULED' ORDER BY id LIMIT 1)",
    },
    // T-0279 (0124): a skip belongs to one loan, so a probe with a skip of A takes that skip's loan.
    FkProbe {
        constraint: "public.loan_installments.loan_installments_added_by_skip_fk",
        target: FkTarget::LoanSkippedMonth,
        statement: "INSERT INTO loan_installments (tenant_id, loan_id, seq, due_month, amount, added_by_skip_id) \
                    SELECT $2, COALESCE((SELECT loan_id FROM loan_skipped_months WHERE id = $1::uuid), \
                    (SELECT id FROM loans WHERE tenant_id = $2 ORDER BY id LIMIT 1)), \
                    98, DATE '2027-02-01', 1000, $1::uuid",
    },
    FkProbe {
        constraint: "public.loan_skipped_months.loan_skipped_months_loan_fk",
        target: FkTarget::Loan,
        statement: "INSERT INTO loan_skipped_months (tenant_id, loan_id, month, amount, counted) \
                    VALUES ($2, $1::uuid, DATE '2027-01-01', 1000, false)",
    },
    FkProbe {
        constraint: "public.loan_skipped_months.loan_skipped_months_source_fk",
        target: FkTarget::LoanSkippedMonth,
        statement: "INSERT INTO loan_skipped_months (tenant_id, loan_id, month, amount, counted, source_skip_id) \
                    SELECT $2, COALESCE((SELECT loan_id FROM loan_skipped_months WHERE id = $1::uuid), \
                    (SELECT id FROM loans WHERE tenant_id = $2 ORDER BY id LIMIT 1)), \
                    DATE '2027-01-01', 1000, false, $1::uuid",
    },
    FkProbe {
        constraint: "public.loan_skipped_months.loan_skipped_months_change_request_fk",
        target: FkTarget::LoanChangeRequest,
        statement: "INSERT INTO loan_skipped_months (tenant_id, loan_id, month, amount, counted, change_request_id) \
                    SELECT $2, id, DATE '2027-01-01', 1000, true, $1::uuid FROM loans WHERE tenant_id = $2 \
                    ORDER BY id LIMIT 1",
    },
    FkProbe {
        constraint: "public.loan_skipped_months.loan_skipped_months_skipped_by_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO loan_skipped_months (tenant_id, loan_id, month, amount, counted, skipped_by_membership_id) \
                    SELECT $2, id, DATE '2027-01-01', 1000, false, $1::uuid FROM loans WHERE tenant_id = $2 \
                    ORDER BY id LIMIT 1",
    },
    FkProbe {
        constraint: "public.loan_skipped_months.loan_skipped_months_undone_by_fk",
        target: FkTarget::Membership,
        statement: "UPDATE loan_skipped_months SET undone_at = now(), undone_by_membership_id = $1::uuid \
                    WHERE tenant_id = $2 AND id = (SELECT id FROM loan_skipped_months WHERE tenant_id = $2 \
                    AND undone_at IS NULL ORDER BY id LIMIT 1)",
    },
    FkProbe {
        constraint: "public.loan_additions.loan_additions_loan_fk",
        target: FkTarget::Loan,
        statement: "INSERT INTO loan_additions (tenant_id, loan_id, field, body, added_by_membership_id) \
                    SELECT $2, $1::uuid, 'GUARANTORS', 'Synthetic', id FROM user_memberships WHERE tenant_id = $2 \
                    ORDER BY id LIMIT 1",
    },
    FkProbe {
        constraint: "public.loan_additions.loan_additions_added_by_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO loan_additions (tenant_id, loan_id, field, body, added_by_membership_id) \
                    SELECT $2, id, 'DESCRIPTION', 'Synthetic', $1::uuid FROM loans WHERE tenant_id = $2 \
                    ORDER BY id LIMIT 1",
    },
    FkProbe {
        constraint: "public.loan_payments.loan_payments_loan_fk",
        target: FkTarget::Loan,
        statement: "INSERT INTO loan_payments (tenant_id, loan_id, amount, paid_on, method, effect, \
                    recorded_by_membership_id) VALUES ($2, $1::uuid, 100, DATE '2027-01-15', 'CASH', 'FULL', $3)",
    },
    FkProbe {
        constraint: "public.loan_payments.loan_payments_recorded_by_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO loan_payments (tenant_id, loan_id, amount, paid_on, method, effect, \
                    recorded_by_membership_id) SELECT $2, id, 100, DATE '2027-01-15', 'CASH', 'FULL', $1::uuid \
                    FROM loans WHERE tenant_id = $2 ORDER BY id LIMIT 1",
    },
    FkProbe {
        constraint: "public.loan_payments.loan_payments_change_request_fk",
        target: FkTarget::LoanChangeRequest,
        statement: "INSERT INTO loan_payments (tenant_id, loan_id, amount, paid_on, method, effect, \
                    recorded_by_membership_id, change_request_id) SELECT $2, id, 100, DATE '2027-01-15', 'CASH', \
                    'FULL', $3, $1::uuid FROM loans WHERE tenant_id = $2 ORDER BY id LIMIT 1",
    },
    FkProbe {
        constraint: "public.loan_change_requests.loan_change_requests_loan_fk",
        target: FkTarget::Loan,
        statement: "INSERT INTO loan_change_requests (tenant_id, loan_id, employee_id, kind, requested_by_membership_id) \
                    SELECT $2, $1::uuid, id, 'POSTPONE', $3 FROM employees WHERE tenant_id = $2 ORDER BY id LIMIT 1",
    },
    FkProbe {
        constraint: "public.loan_change_requests.loan_change_requests_employee_fk",
        target: FkTarget::Employee,
        statement: "WITH n AS (INSERT INTO loans (tenant_id, employee_id, kind, principal, installment_count, first_month) \
                    SELECT $2, id, 'LOAN', 1000, 1, DATE '2027-01-01' FROM employees WHERE tenant_id = $2 ORDER BY id \
                    LIMIT 1 RETURNING id) \
                    INSERT INTO loan_change_requests (tenant_id, loan_id, employee_id, kind, requested_by_membership_id) \
                    SELECT $2, n.id, $1::uuid, 'POSTPONE', $3 FROM n",
    },
    FkProbe {
        constraint: "public.loan_change_requests.loan_change_requests_approval_fk",
        target: FkTarget::ApprovalRequest,
        statement: "UPDATE loan_change_requests SET approval_request_id = $1::uuid WHERE tenant_id = $2 \
                    AND id = (SELECT id FROM loan_change_requests WHERE tenant_id = $2 ORDER BY id LIMIT 1)",
    },
    FkProbe {
        constraint: "public.loan_change_requests.loan_change_requests_requested_by_fk",
        target: FkTarget::Membership,
        statement: "WITH n AS (INSERT INTO loans (tenant_id, employee_id, kind, principal, installment_count, first_month) \
                    SELECT $2, id, 'LOAN', 1000, 1, DATE '2027-01-01' FROM employees WHERE tenant_id = $2 ORDER BY id \
                    LIMIT 1 RETURNING id, employee_id) \
                    INSERT INTO loan_change_requests (tenant_id, loan_id, employee_id, kind, requested_by_membership_id) \
                    SELECT $2, n.id, n.employee_id, 'POSTPONE', $1::uuid FROM n",
    },
    // T-0196 (0047): only an APPROVED early-payment request can be closed (the fixture has one).
    FkProbe {
        constraint: "public.loan_change_requests.loan_change_requests_closed_by_fk",
        target: FkTarget::Membership,
        statement: "UPDATE loan_change_requests SET status = 'NOT_APPLIED', outcome_code = 'WITHDRAWN', \
                    closed_at = now(), closed_by_membership_id = $1::uuid WHERE tenant_id = $2 \
                    AND id = (SELECT id FROM loan_change_requests WHERE tenant_id = $2 AND kind = 'SETTLE' \
                    AND status = 'APPROVED' ORDER BY id LIMIT 1)",
    },
    FkProbe {
        constraint: "public.loan_consents.loan_consents_loan_fk",
        target: FkTarget::Loan,
        statement: "INSERT INTO loan_consents (tenant_id, loan_id, seq, answer, principal, installment, month, together, \
                    monthly_wage, share_bp, limit_bp, loans, answered_by_membership_id) VALUES ($2, $1::uuid, 99, \
                    'AGREED', 1000, 1000, DATE '2027-01-01', 1000, 5000, 2000, 1000, '[]', $3)",
    },
    // seq 100: the loan picked may already have an answer.
    FkProbe {
        constraint: "public.loan_consents.loan_consents_by_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO loan_consents (tenant_id, loan_id, seq, answer, principal, installment, month, together, \
                    monthly_wage, share_bp, limit_bp, loans, answered_by_membership_id) SELECT $2, id, 100, 'AGREED', \
                    1000, 1000, DATE '2027-01-01', 1000, 5000, 2000, 1000, '[]', $1::uuid \
                    FROM loans WHERE tenant_id = $2 ORDER BY id LIMIT 1",
    },
    FkProbe {
        constraint: "public.loan_disbursement_corrections.loan_disbursement_corrections_loan_fk",
        target: FkTarget::Loan,
        statement: "INSERT INTO loan_disbursement_corrections (tenant_id, loan_id, seq, paid_on, method, reason, \
                    corrected_by_membership_id) VALUES ($2, $1::uuid, 1, DATE '2027-01-15', 'CASH', \
                    'Synthetic reason', $3)",
    },
    // seq 100: the loan picked may already have a correction 1.
    FkProbe {
        constraint: "public.loan_disbursement_corrections.loan_disbursement_corrections_by_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO loan_disbursement_corrections (tenant_id, loan_id, seq, paid_on, method, reason, \
                    corrected_by_membership_id) SELECT $2, id, 100, DATE '2027-01-15', 'CASH', 'Synthetic reason', \
                    $1::uuid FROM loans WHERE tenant_id = $2 ORDER BY id LIMIT 1",
    },
    FkProbe {
        constraint: "public.loan_events.loan_events_loan_fk",
        target: FkTarget::Loan,
        statement: "INSERT INTO loan_events (tenant_id, loan_id, kind) VALUES ($2, $1::uuid, 'POSTPONED')",
    },
    FkProbe {
        constraint: "public.loan_events.loan_events_change_request_fk",
        target: FkTarget::LoanChangeRequest,
        statement: "INSERT INTO loan_events (tenant_id, loan_id, kind, change_request_id) \
                    SELECT $2, id, 'CHANGE_DECIDED', $1::uuid FROM loans WHERE tenant_id = $2 ORDER BY id LIMIT 1",
    },
    FkProbe {
        constraint: "public.loan_events.loan_events_actor_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO loan_events (tenant_id, loan_id, kind, actor_membership_id) \
                    SELECT $2, id, 'POSTPONED', $1::uuid FROM loans WHERE tenant_id = $2 ORDER BY id LIMIT 1",
    },
    FkProbe {
        constraint: "public.eos_settlements.eos_settlements_employee_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO eos_settlements (tenant_id, employee_id, termination_type, last_working_day, \
                    service_days, wage_base, award_amount, leave_encashment, loan_deduction, net_amount, calculation) \
                    VALUES ($2, $1::uuid, 'RESIGNATION', DATE '2026-12-31', 365, 100, 0, 0, 0, 0, '{}')",
    },
    FkProbe {
        constraint: "public.eos_settlements.eos_settlements_created_by_fk",
        target: FkTarget::Membership,
        statement: "WITH l AS (SELECT id FROM legal_entities WHERE tenant_id = $2 LIMIT 1), \
                    e AS (INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
                    family_name_en, nationality, gender, hire_date, legal_entity_id) \
                    SELECT $2, 'probe_' || left(md5(random()::text), 10), 'أ', 'ب', 'P', 'B', 'SAU', 'MALE', DATE '2026-01-01', l.id FROM l RETURNING id) \
                    INSERT INTO eos_settlements (tenant_id, employee_id, termination_type, last_working_day, service_days, \
                    wage_base, award_amount, leave_encashment, loan_deduction, net_amount, calculation, \
                    created_by_membership_id) \
                    SELECT $2, e.id, 'RESIGNATION', DATE '2026-12-31', 365, 100, 0, 0, 0, 0, '{}', $1::uuid FROM e",
    },
    FkProbe {
        constraint: "public.eos_settlements.eos_settlements_approval_fk",
        target: FkTarget::ApprovalRequest,
        statement: "UPDATE eos_settlements SET approval_request_id = $1::uuid WHERE tenant_id = $2 \
                    AND id = (SELECT id FROM eos_settlements WHERE tenant_id = $2 AND status = 'DRAFT' ORDER BY id LIMIT 1)",
    },
    // T-0152 (0074): an exit case belongs to an employee, a takeover person, a creator and a settlement of the same
    // company; its history to a case and an actor of the same company. A's seeded case is changed with its version.
    FkProbe {
        constraint: "public.exit_cases.exit_cases_employee_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO exit_cases (tenant_id, employee_id, initiated_by, legal_reason, notice_date, \
                    last_working_day, notice_required_days, notice_given_days) \
                    VALUES ($2, $1::uuid, 'NONE', 'RETIREMENT', DATE '2026-12-01', DATE '2026-12-31', 0, 30)",
    },
    FkProbe {
        constraint: "public.exit_cases.exit_cases_takeover_fk",
        target: FkTarget::Employee,
        statement: "UPDATE exit_cases SET takeover_employee_id = $1::uuid, version = version + 1 WHERE tenant_id = $2 \
                    AND id = (SELECT id FROM exit_cases WHERE tenant_id = $2 AND status = 'DRAFT' ORDER BY id LIMIT 1)",
    },
    FkProbe {
        constraint: "public.exit_cases.exit_cases_created_by_fk",
        target: FkTarget::Membership,
        statement: "WITH l AS (SELECT id FROM legal_entities WHERE tenant_id = $2 LIMIT 1), \
                    e AS (INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
                    family_name_en, nationality, gender, hire_date, legal_entity_id) \
                    SELECT $2, 'probe_' || left(md5(random()::text), 10), 'أ', 'ب', 'P', 'B', 'SAU', 'MALE', DATE '2026-01-01', l.id FROM l RETURNING id) \
                    INSERT INTO exit_cases (tenant_id, employee_id, initiated_by, legal_reason, notice_date, last_working_day, \
                    notice_required_days, notice_given_days, created_by_membership_id) \
                    SELECT $2, e.id, 'NONE', 'RETIREMENT', DATE '2026-12-01', DATE '2026-12-31', 0, 30, $1::uuid FROM e",
    },
    FkProbe {
        constraint: "public.exit_case_events.exit_case_events_case_fk",
        target: FkTarget::ExitCase,
        statement: "INSERT INTO exit_case_events (tenant_id, case_id, kind) VALUES ($2, $1::uuid, 'CREATED')",
    },
    FkProbe {
        constraint: "public.exit_case_events.exit_case_events_actor_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO exit_case_events (tenant_id, case_id, kind, actor_membership_id) \
                    SELECT $2, id, 'CHANGED', $1::uuid FROM exit_cases WHERE tenant_id = $2 ORDER BY id LIMIT 1",
    },
    // T-0257 (0115): a resignation request belongs to an employee, a requester, an approval request and an exit
    // case of the same company. The last two are not INSERT columns: A's seeded request is changed.
    FkProbe {
        constraint: "public.resignation_requests.resignation_requests_employee_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO resignation_requests (tenant_id, employee_id, requested_on, last_working_day, \
                    reason_code, notice_required_days, notice_given_days, notice_shortfall_days) \
                    VALUES ($2, $1::uuid, DATE '2026-12-01', DATE '2026-12-31', 'PERSONAL', 30, 30, 0)",
    },
    FkProbe {
        constraint: "public.resignation_requests.resignation_requests_requested_by_fk",
        target: FkTarget::Membership,
        statement: "WITH l AS (SELECT id FROM legal_entities WHERE tenant_id = $2 LIMIT 1), \
                    e AS (INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
                    family_name_en, nationality, gender, hire_date, legal_entity_id) \
                    SELECT $2, 'probe_' || left(md5(random()::text), 10), 'أ', 'ب', 'P', 'B', 'SAU', 'MALE', DATE '2026-01-01', l.id FROM l RETURNING id) \
                    INSERT INTO resignation_requests (tenant_id, employee_id, requested_on, last_working_day, \
                    reason_code, notice_required_days, notice_given_days, notice_shortfall_days, \
                    requested_by_membership_id) \
                    SELECT $2, e.id, DATE '2026-12-01', DATE '2026-12-31', 'PERSONAL', 30, 30, 0, $1::uuid FROM e",
    },
    FkProbe {
        constraint: "public.resignation_requests.resignation_requests_approval_fk",
        target: FkTarget::ApprovalRequest,
        statement: "UPDATE resignation_requests SET approval_request_id = $1::uuid WHERE tenant_id = $2 \
                    AND id = (SELECT id FROM resignation_requests WHERE tenant_id = $2 ORDER BY id LIMIT 1)",
    },
    FkProbe {
        constraint: "public.resignation_requests.resignation_requests_exit_case_fk",
        target: FkTarget::ExitCase,
        statement: "UPDATE resignation_requests SET exit_case_id = $1::uuid WHERE tenant_id = $2 \
                    AND id = (SELECT id FROM resignation_requests WHERE tenant_id = $2 ORDER BY id LIMIT 1)",
    },
    FkProbe {
        constraint: "public.eos_settlements.eos_settlements_exit_case_fk",
        target: FkTarget::ExitCase,
        statement: "UPDATE eos_settlements SET exit_case_id = $1::uuid WHERE tenant_id = $2 \
                    AND id = (SELECT id FROM eos_settlements WHERE tenant_id = $2 AND status = 'DRAFT' ORDER BY id LIMIT 1)",
    },
    // T-0290 S-C (0156): the group and the person who stated it are of the same company.
    FkProbe {
        constraint: "public.eos_settlement_settings.eos_settlement_settings_updated_by_fk",
        target: FkTarget::Membership,
        statement: "UPDATE eos_settlement_settings SET updated_by_membership_id = $1::uuid WHERE tenant_id = $2",
    },
    FkProbe {
        constraint: "public.eos_group_leave_pay.eos_group_leave_pay_group_fk",
        target: FkTarget::PayGroup,
        statement: "INSERT INTO eos_group_leave_pay (tenant_id, pay_group_id, basis, updated_by_membership_id) \
                    SELECT $2, $1::uuid, 'FULL', $3",
    },
    FkProbe {
        constraint: "public.eos_group_leave_pay.eos_group_leave_pay_updated_by_fk",
        target: FkTarget::Membership,
        statement: "UPDATE eos_group_leave_pay SET updated_by_membership_id = $1::uuid WHERE tenant_id = $2",
    },
    FkProbe {
        constraint: "public.eos_settlement_formulas.eos_settlement_formulas_group_fk",
        target: FkTarget::PayGroup,
        statement: "INSERT INTO eos_settlement_formulas (tenant_id, pay_group_id, formula, effective_from, seq, created_by_membership_id) \
                    SELECT $2, $1::uuid, 'ART_77', DATE '2026-01-01', 1, $3",
    },
    FkProbe {
        constraint: "public.eos_settlement_formulas.eos_settlement_formulas_created_by_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO eos_settlement_formulas (tenant_id, pay_group_id, formula, effective_from, seq, created_by_membership_id) \
                    SELECT $2, g.id, 'ART_77', DATE '2026-01-01', 2, $1::uuid FROM payroll_pay_groups g \
                    WHERE g.tenant_id = $2 ORDER BY g.id LIMIT 1",
    },
    // T-0290 S-G (0158): an entry, an edit and a remark belong to a settlement and a person of the same company.
    FkProbe {
        constraint: "public.eos_settlement_entries.eos_settlement_entries_settlement_fk",
        target: FkTarget::EosSettlement,
        statement: "INSERT INTO eos_settlement_entries (tenant_id, settlement_id, kind, code, name_ar, amount, note, idempotency_key, created_by_membership_id) \
                    SELECT $2, $1::uuid, 'ADDITION', 'SYNTHETIC', 'إضافة', 100, 'Synthetic', gen_random_uuid(), $3",
    },
    FkProbe {
        constraint: "public.eos_settlement_entries.eos_settlement_entries_created_by_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO eos_settlement_entries (tenant_id, settlement_id, kind, code, name_ar, amount, note, idempotency_key, created_by_membership_id) \
                    SELECT $2, s.id, 'ADDITION', 'SYNTHETIC', 'إضافة', 100, 'Synthetic', gen_random_uuid(), $1::uuid FROM eos_settlements s \
                    WHERE s.tenant_id = $2 AND s.status = 'DRAFT' ORDER BY s.id LIMIT 1",
    },
    FkProbe {
        constraint: "public.eos_settlement_requests.eos_settlement_requests_settlement_fk",
        target: FkTarget::EosSettlement,
        statement: "WITH n AS (INSERT INTO eos_settlement_entries (tenant_id, settlement_id, kind, code, name_ar, amount, idempotency_key, created_by_membership_id) \
                      SELECT $2, s.id, 'ADDITION', 'SYNTHETIC', 'إضافة', 100, gen_random_uuid(), $3 FROM eos_settlements s \
                      WHERE s.tenant_id = $2 AND s.status = 'DRAFT' ORDER BY s.id LIMIT 1 RETURNING id) \
                    INSERT INTO eos_settlement_requests (tenant_id, settlement_id, entry_id, request_kind, request_id, first_day, last_day) \
                    SELECT $2, $1::uuid, n.id, 'BUSINESS_TRIP', gen_random_uuid(), DATE '2026-12-01', DATE '2026-12-02' FROM n",
    },
    FkProbe {
        constraint: "public.eos_settlement_requests.eos_settlement_requests_entry_fk",
        target: FkTarget::EosSettlementEntry,
        statement: "INSERT INTO eos_settlement_requests (tenant_id, settlement_id, entry_id, request_kind, request_id, first_day, last_day) \
                    SELECT $2, s.id, $1::uuid, 'BUSINESS_TRIP', gen_random_uuid(), DATE '2026-12-01', DATE '2026-12-02' FROM eos_settlements s \
                    WHERE s.tenant_id = $2 AND s.status = 'DRAFT' ORDER BY s.id LIMIT 1",
    },
    FkProbe {
        constraint: "public.eos_settlement_edits.eos_settlement_edits_settlement_fk",
        target: FkTarget::EosSettlement,
        statement: "INSERT INTO eos_settlement_edits (tenant_id, settlement_id, part, calculated, amount, reason, edited_by_membership_id) \
                    SELECT $2, $1::uuid, 'AWARD', 100, 90, left('Synthetic reason ' || 'Synthetic', 300), $3",
    },
    FkProbe {
        constraint: "public.eos_settlement_edits.eos_settlement_edits_edited_by_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO eos_settlement_edits (tenant_id, settlement_id, part, calculated, amount, reason, edited_by_membership_id) \
                    SELECT $2, s.id, 'AWARD', 100, 90, left('Synthetic reason ' || 'Synthetic', 300), $1::uuid FROM eos_settlements s \
                    WHERE s.tenant_id = $2 AND s.status = 'DRAFT' ORDER BY s.id LIMIT 1",
    },
    FkProbe {
        constraint: "public.eos_settlement_remarks.eos_settlement_remarks_settlement_fk",
        target: FkTarget::EosSettlement,
        statement: "INSERT INTO eos_settlement_remarks (tenant_id, settlement_id, body, idempotency_key, created_by_membership_id) \
                    SELECT $2, $1::uuid, left('Synthetic', 300), gen_random_uuid(), $3",
    },
    FkProbe {
        constraint: "public.eos_settlement_remarks.eos_settlement_remarks_created_by_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO eos_settlement_remarks (tenant_id, settlement_id, body, idempotency_key, created_by_membership_id) \
                    SELECT $2, s.id, left('Synthetic', 300), gen_random_uuid(), $1::uuid FROM eos_settlements s \
                    WHERE s.tenant_id = $2 AND s.status = 'DRAFT' ORDER BY s.id LIMIT 1",
    },
    // T-0290 S-SHEET (0170): a request belongs to a settlement of the same company, and so does everybody it names.
    FkProbe {
        constraint: "public.eos_settlement_sheets.eos_settlement_sheets_settlement_fk",
        target: FkTarget::EosSettlement,
        statement: "INSERT INTO eos_settlement_sheets (tenant_id, settlement_id, asked_by_membership_id) SELECT $2, $1::uuid, $3",
    },
    FkProbe {
        constraint: "public.eos_settlement_sheets.eos_settlement_sheets_asked_by_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO eos_settlement_sheets (tenant_id, settlement_id, asked_by_membership_id) \
                    SELECT $2, s.id, $1::uuid FROM eos_settlements s WHERE s.tenant_id = $2 AND s.status = 'DRAFT' \
                    AND NOT EXISTS (SELECT 1 FROM eos_settlement_sheets w WHERE w.tenant_id = s.tenant_id AND w.settlement_id = s.id) \
                    ORDER BY s.id LIMIT 1",
    },
    FkProbe {
        constraint: "public.eos_settlement_sheets.eos_settlement_sheets_handed_to_fk",
        target: FkTarget::Membership,
        statement: "UPDATE eos_settlement_sheets SET handed_to_membership_id = $1::uuid WHERE tenant_id = $2 \
                    AND id = (SELECT id FROM eos_settlement_sheets WHERE tenant_id = $2 AND state = 'PENDING' ORDER BY id LIMIT 1)",
    },
    FkProbe {
        constraint: "public.eos_settlement_sheets.eos_settlement_sheets_decided_by_fk",
        target: FkTarget::Membership,
        statement: "UPDATE eos_settlement_sheets SET state = 'DISMISSED', decided_at = now(), reason = 'Synthetic', \
                    decided_by_membership_id = $1::uuid WHERE tenant_id = $2 \
                    AND id = (SELECT id FROM eos_settlement_sheets WHERE tenant_id = $2 AND state = 'PENDING' ORDER BY id LIMIT 1)",
    },
    // T-0290 (0174): a settlement, a changed day, a person and a chooser of the same company.
    FkProbe {
        constraint: "public.payroll_settlement_differences.payroll_settlement_differences_settlement_fk",
        target: FkTarget::EosSettlement,
        statement: "INSERT INTO payroll_settlement_differences (tenant_id, settlement_id, difference_id, employee_id, choice, facts_digest, chosen_by_membership_id) \
                    SELECT $2, $1::uuid, d.id, d.employee_id, 'TAKE', repeat('0', 64), $3 FROM time_sheet_differences d \
                    WHERE d.tenant_id = $2 AND NOT EXISTS (SELECT 1 FROM payroll_settlement_differences w WHERE w.tenant_id = d.tenant_id AND w.difference_id = d.id) ORDER BY d.id LIMIT 1",
    },
    FkProbe {
        constraint: "public.payroll_settlement_differences.payroll_settlement_differences_difference_fk",
        target: FkTarget::TimeSheetDifference,
        statement: "INSERT INTO payroll_settlement_differences (tenant_id, settlement_id, difference_id, employee_id, choice, facts_digest, chosen_by_membership_id) \
                    SELECT $2, s.id, $1::uuid, s.employee_id, 'TAKE', repeat('0', 64), $3 FROM eos_settlements s \
                    WHERE s.tenant_id = $2 AND s.status = 'DRAFT' ORDER BY s.id LIMIT 1",
    },
    FkProbe {
        constraint: "public.payroll_settlement_differences.payroll_settlement_differences_employee_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO payroll_settlement_differences (tenant_id, settlement_id, difference_id, employee_id, choice, facts_digest, chosen_by_membership_id) \
                    SELECT $2, s.id, d.id, $1::uuid, 'TAKE', repeat('0', 64), $3 FROM time_sheet_differences d JOIN eos_settlements s ON s.tenant_id = d.tenant_id AND s.status = 'DRAFT' \
                    WHERE d.tenant_id = $2 AND NOT EXISTS (SELECT 1 FROM payroll_settlement_differences w WHERE w.tenant_id = d.tenant_id AND w.difference_id = d.id) ORDER BY d.id, s.id LIMIT 1",
    },
    FkProbe {
        constraint: "public.payroll_settlement_differences.payroll_settlement_differences_chosen_by_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO payroll_settlement_differences (tenant_id, settlement_id, difference_id, employee_id, choice, facts_digest, chosen_by_membership_id) \
                    SELECT $2, s.id, d.id, d.employee_id, 'TAKE', repeat('0', 64), $1::uuid FROM time_sheet_differences d JOIN eos_settlements s ON s.tenant_id = d.tenant_id AND s.status = 'DRAFT' \
                    WHERE d.tenant_id = $2 AND NOT EXISTS (SELECT 1 FROM payroll_settlement_differences w WHERE w.tenant_id = d.tenant_id AND w.difference_id = d.id) ORDER BY d.id, s.id LIMIT 1",
    },
    // T-0290 (0176): a paid day and a deducted penalty belong to a settlement of the same company and person.
    FkProbe {
        constraint: "public.payroll_settled_days.payroll_settled_days_settlement_fk",
        target: FkTarget::EosSettlement,
        statement: "INSERT INTO payroll_settled_days (tenant_id, settlement_id, employee_id, work_date) \
                    SELECT $2, $1::uuid, id, DATE '2020-02-02' FROM employees WHERE tenant_id = $2 AND $3::uuid IS NOT NULL ORDER BY id LIMIT 1",
    },
    FkProbe {
        constraint: "public.discipline_violations.discipline_violations_settlement_fk",
        target: FkTarget::EosSettlement,
        statement: "UPDATE discipline_violations SET deducted_by_settlement_id = $1::uuid WHERE tenant_id = $2 AND $3::uuid IS NOT NULL \
                    AND id = (SELECT id FROM discipline_violations WHERE tenant_id = $2 AND deducted_at IS NULL \
                              AND status IN ('PENDING_APPROVAL', 'APPROVED') ORDER BY id LIMIT 1)",
    },
    // T-0290 (0160): a correction belongs to a version and a writer of the same company.
    FkProbe {
        constraint: "public.eos_rule_corrections.eos_rule_corrections_rules_fk",
        target: FkTarget::EosRules,
        statement: "INSERT INTO eos_rule_corrections (tenant_id, rules_id, seq, rules, reason, created_by_membership_id) \
                    VALUES ($2, $1::uuid, 1, '{}', 'Synthetic reason', $3)",
    },
    FkProbe {
        constraint: "public.eos_rule_corrections.eos_rule_corrections_created_by_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO eos_rule_corrections (tenant_id, rules_id, seq, rules, reason, created_by_membership_id) \
                    SELECT $2, r.id, 900, '{}', 'Synthetic reason', $1::uuid FROM eos_rules r WHERE r.tenant_id = $2 \
                    ORDER BY r.id LIMIT 1",
    },
    // T-0152 S2 (0118): a payment belongs to a settlement and a recorder of the same company. The second probe
    // pays one of A's CONFIRMED settlements that has no payment yet.
    FkProbe {
        constraint: "public.eos_settlement_payments.eos_settlement_payments_settlement_fk",
        target: FkTarget::EosSettlement,
        statement: "INSERT INTO eos_settlement_payments (tenant_id, settlement_id, amount, paid_on, method, reference, \
                    recorded_by_membership_id) \
                    VALUES ($2, $1::uuid, 100, DATE '2026-12-31', 'BANK_TRANSFER', 'TRX-1', $3)",
    },
    FkProbe {
        constraint: "public.eos_settlement_payments.eos_settlement_payments_recorded_by_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO eos_settlement_payments (tenant_id, settlement_id, amount, paid_on, method, reference, \
                    recorded_by_membership_id) \
                    SELECT $2, s.id, s.net_amount, DATE '2026-12-31', 'BANK_TRANSFER', 'TRX-1', $1::uuid \
                    FROM eos_settlements s WHERE s.tenant_id = $2 AND s.status = 'CONFIRMED' \
                    AND NOT EXISTS (SELECT 1 FROM eos_settlement_payments o WHERE o.tenant_id = s.tenant_id \
                      AND o.settlement_id = s.id) ORDER BY s.id LIMIT 1",
    },
    // T-0152 (0123): a reversal belongs to a payment and a person of the same company, and the payment recorded after
    // it names a reversal of the same settlement.
    FkProbe {
        constraint: "public.eos_settlement_payments.eos_settlement_payments_replaces_fk",
        target: FkTarget::EosSettlementPaymentReversal,
        statement: "INSERT INTO eos_settlement_payments (tenant_id, settlement_id, amount, paid_on, method, reference, \
                    recorded_by_membership_id, replaces_reversal_id) \
                    SELECT $2, s.id, s.net_amount, DATE '2026-12-31', 'BANK_TRANSFER', 'TRX-1', $3, $1::uuid \
                    FROM eos_settlements s WHERE s.tenant_id = $2 AND s.status = 'CONFIRMED' ORDER BY s.id LIMIT 1",
    },
    FkProbe {
        constraint: "public.eos_settlement_payment_reversals.eos_settlement_payment_reversals_payment_fk",
        target: FkTarget::EosSettlementPayment,
        statement: "INSERT INTO eos_settlement_payment_reversals (tenant_id, settlement_id, payment_id, reason, \
                    idempotency_key, reversed_by_membership_id) \
                    SELECT $2, s.id, $1::uuid, 'Synthetic reason', gen_random_uuid(), $3 \
                    FROM eos_settlements s WHERE s.tenant_id = $2 AND s.status = 'CONFIRMED' ORDER BY s.id LIMIT 1",
    },
    FkProbe {
        constraint: "public.eos_settlement_payment_reversals.eos_settlement_payment_reversals_reversed_by_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO eos_settlement_payment_reversals (tenant_id, settlement_id, payment_id, reason, \
                    idempotency_key, reversed_by_membership_id) \
                    SELECT $2, y.settlement_id, y.id, 'Synthetic reason', gen_random_uuid(), $1::uuid \
                    FROM eos_settlement_payments y WHERE y.tenant_id = $2 \
                    AND NOT EXISTS (SELECT 1 FROM eos_settlement_payment_reversals r WHERE r.tenant_id = y.tenant_id \
                      AND r.payment_id = y.id) ORDER BY y.id LIMIT 1",
    },
    // T-0211 S1 (0094): a renewal points at a contract of the same company; a review at an employee, a
    // contract, a next contract, an exit case, a history line and members of the same company. A's seeded
    // review (undecided) is changed for the columns written only later.
    FkProbe {
        constraint: "public.contracts.contracts_renewed_from_fk",
        target: FkTarget::Contract,
        statement: "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, weekly_hours, basic_salary, \
                    renewed_from_contract_id, renewal_no, first_term_start_date) \
                    SELECT $2, id, 'INDEFINITE', DATE '2026-01-01', 48, 100000, $1::uuid, 1, DATE '2025-01-01' \
                    FROM employees WHERE tenant_id = $2 ORDER BY id LIMIT 1",
    },
    FkProbe {
        constraint: "public.contract_pay_changes.contract_pay_changes_contract_fk",
        target: FkTarget::Contract,
        statement: "INSERT INTO contract_pay_changes (tenant_id, contract_id, change_no, effective_from, basic_salary, \
                    housing_allowance, other_allowances, reason, history_event_id, created_by_membership_id) \
                    SELECT $2, $1::uuid, 97, DATE '2026-12-01', 100000, 0, 0, 'probe', id, $3 FROM employment_events \
                    WHERE tenant_id = $2 ORDER BY id LIMIT 1",
    },
    FkProbe {
        constraint: "public.contract_pay_changes.contract_pay_changes_history_event_fk",
        target: FkTarget::EmploymentEvent,
        statement: "INSERT INTO contract_pay_changes (tenant_id, contract_id, change_no, effective_from, basic_salary, \
                    housing_allowance, other_allowances, reason, history_event_id, created_by_membership_id) \
                    SELECT $2, id, 98, DATE '2026-12-01', 100000, 0, 0, 'probe', $1::uuid, $3 FROM contracts \
                    WHERE tenant_id = $2 ORDER BY id LIMIT 1",
    },
    FkProbe {
        constraint: "public.contract_pay_changes.contract_pay_changes_created_by_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO contract_pay_changes (tenant_id, contract_id, change_no, effective_from, basic_salary, \
                    housing_allowance, other_allowances, reason, history_event_id, created_by_membership_id) \
                    SELECT $2, c.id, 99, DATE '2026-12-01', 100000, 0, 0, 'probe', (SELECT id FROM employment_events \
                    WHERE tenant_id = $2 ORDER BY id LIMIT 1), $1::uuid FROM contracts c WHERE c.tenant_id = $2 \
                    ORDER BY c.id LIMIT 1",
    },
    FkProbe {
        constraint: "public.contract_reviews.contract_reviews_employee_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO contract_reviews (tenant_id, employee_id, contract_id, subject, stage, due_date) \
                    SELECT $2, $1::uuid, id, 'CONTRACT_END', 0, DATE '2026-12-31' FROM contracts \
                    WHERE tenant_id = $2 ORDER BY id LIMIT 1",
    },
    FkProbe {
        constraint: "public.contract_reviews.contract_reviews_contract_fk",
        target: FkTarget::Contract,
        statement: "INSERT INTO contract_reviews (tenant_id, employee_id, contract_id, subject, stage, due_date) \
                    SELECT $2, id, $1::uuid, 'CONTRACT_END', 0, DATE '2026-12-31' FROM employees \
                    WHERE tenant_id = $2 ORDER BY id LIMIT 1",
    },
    FkProbe {
        constraint: "public.contract_reviews.contract_reviews_next_contract_fk",
        target: FkTarget::Contract,
        statement: "INSERT INTO contract_reviews (tenant_id, employee_id, contract_id, subject, stage, due_date, decision, \
                    reason, decided_on, decided_at, next_contract_id) \
                    SELECT $2, employee_id, id, 'CONTRACT_END', 0, DATE '2026-12-31', 'RENEW', 'x', DATE '2026-12-01', \
                    now(), $1::uuid FROM contracts WHERE tenant_id = $2 ORDER BY id LIMIT 1",
    },
    FkProbe {
        constraint: "public.contract_reviews.contract_reviews_exit_case_fk",
        target: FkTarget::ExitCase,
        statement: "INSERT INTO contract_reviews (tenant_id, employee_id, contract_id, subject, stage, due_date, decision, \
                    reason, decided_on, decided_at, last_working_day, exit_case_id) \
                    SELECT $2, employee_id, id, 'CONTRACT_END', 0, DATE '2026-12-31', 'NOT_RENEW', 'x', DATE '2026-12-01', \
                    now(), DATE '2026-12-31', $1::uuid FROM contracts WHERE tenant_id = $2 ORDER BY id LIMIT 1",
    },
    FkProbe {
        constraint: "public.contract_reviews.contract_reviews_history_event_fk",
        target: FkTarget::EmploymentEvent,
        statement: "INSERT INTO contract_reviews (tenant_id, employee_id, contract_id, subject, stage, due_date, decision, \
                    reason, decided_on, decided_at, last_working_day, history_event_id) \
                    SELECT $2, employee_id, id, 'CONTRACT_END', 0, DATE '2026-12-31', 'NOT_RENEW', 'x', DATE '2026-12-01', \
                    now(), DATE '2026-12-31', $1::uuid FROM contracts WHERE tenant_id = $2 ORDER BY id LIMIT 1",
    },
    FkProbe {
        constraint: "public.contract_reviews.contract_reviews_opinion_by_fk",
        target: FkTarget::Membership,
        statement: "UPDATE contract_reviews SET opinion_by_membership_id = $1::uuid WHERE tenant_id = $2 \
                    AND id = (SELECT id FROM contract_reviews WHERE tenant_id = $2 AND decision IS NULL ORDER BY id LIMIT 1)",
    },
    FkProbe {
        constraint: "public.contract_reviews.contract_reviews_decided_by_fk",
        target: FkTarget::Membership,
        statement: "UPDATE contract_reviews SET decision = 'CONFIRM', reason = 'x', decided_on = DATE '2026-12-01', \
                    decided_at = now(), decided_by_membership_id = $1::uuid WHERE tenant_id = $2 \
                    AND id = (SELECT id FROM contract_reviews WHERE tenant_id = $2 AND decision IS NULL \
                    AND subject = 'PROBATION_END' ORDER BY id LIMIT 1)",
    },
    // T-0123 letters (A's own employee / PENDING letter next to the attacked FK; the columns that
    // are only UPDATE-able are probed with an UPDATE of A's rows).
    FkProbe {
        constraint: "public.hr_letters.hr_letters_employee_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO hr_letters (tenant_id, employee_id, letter_type, language) \
                    VALUES ($2, $1::uuid, 'EXPERIENCE', 'AR')",
    },
    FkProbe {
        constraint: "public.hr_letters.hr_letters_requested_by_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO hr_letters (tenant_id, employee_id, letter_type, language, requested_by_membership_id) \
                    SELECT $2, e.id, 'EXPERIENCE', 'AR', $1::uuid FROM employees e WHERE e.tenant_id = $2 LIMIT 1",
    },
    FkProbe {
        constraint: "public.hr_letters.hr_letters_approval_fk",
        target: FkTarget::ApprovalRequest,
        statement: "UPDATE hr_letters SET approval_request_id = $1::uuid WHERE tenant_id = $2 \
                    AND id = (SELECT id FROM hr_letters WHERE tenant_id = $2 AND status = 'PENDING' ORDER BY id LIMIT 1)",
    },
    FkProbe {
        constraint: "public.hr_letters.hr_letters_template_fk",
        target: FkTarget::LetterTemplate,
        statement: "UPDATE hr_letters SET template_id = $1::uuid WHERE tenant_id = $2 \
                    AND id = (SELECT id FROM hr_letters WHERE tenant_id = $2 AND status = 'PENDING' ORDER BY id LIMIT 1)",
    },
    // T-0176 S1: a version of another tenant's kind; a version saved by another tenant's member (its
    // own kind is created in the same statement, the code derives from $1).
    FkProbe {
        constraint: "public.letter_template_versions.letter_template_versions_kind_fk",
        target: FkTarget::LetterKindCode,
        statement: "INSERT INTO letter_template_versions (tenant_id, kind_code, language, version_no, title, body) \
                    VALUES ($2, $1, 'EN', 1, 'probe', 'probe')",
    },
    FkProbe {
        constraint: "public.letter_template_versions.letter_template_versions_saved_by_fk",
        target: FkTarget::Membership,
        statement: "WITH k AS (INSERT INTO letter_kinds (tenant_id, code, origin, name_ar, name_en) \
                    VALUES ($2, 'co_p' || left(md5($1), 12), 'COMPANY', 'نوع خطاب', 'probe') \
                    RETURNING tenant_id, code) \
                    INSERT INTO letter_template_versions (tenant_id, kind_code, language, version_no, title, body, \
                    saved_by_membership_id) SELECT tenant_id, code, 'EN', 1, 'probe', 'probe', $1::uuid FROM k",
    },
    // T-0176 S2: a letter printed with another tenant's wording version; a number series of another
    // tenant's legal entity; a counter of another tenant's series.
    FkProbe {
        constraint: "public.hr_letters.hr_letters_template_version_fk",
        target: FkTarget::LetterTemplateVersion,
        statement: "UPDATE hr_letters SET template_version_id = $1::uuid WHERE tenant_id = $2 \
                    AND id = (SELECT id FROM hr_letters WHERE tenant_id = $2 AND status = 'PENDING' ORDER BY id LIMIT 1)",
    },
    FkProbe {
        constraint: "public.letter_number_series.letter_number_series_legal_entity_fk",
        target: FkTarget::LegalEntity,
        statement: "INSERT INTO letter_number_series (tenant_id, legal_entity_id, prefix, year_basis, padding) \
                    VALUES ($2, $1::uuid, upper(left(md5($1), 12)), 'GREGORIAN', 3)",
    },
    FkProbe {
        constraint: "public.letter_number_counters.letter_number_counters_series_fk",
        target: FkTarget::LetterNumberSeries,
        statement: "INSERT INTO letter_number_counters (tenant_id, series_id, year, next_value) \
                    VALUES ($2, $1::uuid, 0, 1)",
    },
    FkProbe {
        constraint: "public.hr_letters.hr_letters_revoked_by_fk",
        target: FkTarget::Membership,
        statement: "UPDATE hr_letters SET revoked_by_membership_id = $1::uuid WHERE tenant_id = $2 \
                    AND id = (SELECT id FROM hr_letters WHERE tenant_id = $2 AND status = 'PENDING' ORDER BY id LIMIT 1)",
    },
    // T-0124 custody + discipline (A's own employee / a fresh A asset next to the attacked FK; the
    // columns that are only UPDATE-able are probed with an UPDATE of A's rows).
    FkProbe {
        constraint: "public.custody_assignments.custody_assignments_asset_fk",
        target: FkTarget::CustodyAsset,
        statement: "INSERT INTO custody_assignments (tenant_id, asset_id, employee_id, assigned_on, condition_out) \
                    SELECT $2, $1::uuid, e.id, DATE '2026-02-01', 'GOOD' FROM employees e WHERE e.tenant_id = $2 LIMIT 1",
    },
    FkProbe {
        constraint: "public.custody_assignments.custody_assignments_employee_fk",
        target: FkTarget::Employee,
        statement: "WITH a AS (INSERT INTO custody_assets (tenant_id, asset_code, category, name) \
                    VALUES ($2, 'probe_' || left(md5(random()::text), 10), 'KEY', 'probe') RETURNING id) \
                    INSERT INTO custody_assignments (tenant_id, asset_id, employee_id, assigned_on, condition_out) \
                    SELECT $2, a.id, $1::uuid, DATE '2026-02-01', 'GOOD' FROM a",
    },
    // T-0154 B2 custody lifecycle.
    FkProbe {
        constraint: "public.custody_assets.custody_assets_type_fk",
        target: FkTarget::CustodyType,
        statement: "INSERT INTO custody_assets (tenant_id, asset_code, category, name, type_id) \
                    VALUES ($2, 'probe_' || left(md5(random()::text), 10), 'KEY', 'probe', $1::uuid)",
    },
    FkProbe {
        constraint: "public.custody_assignments.custody_assignments_undertaking_fk",
        target: FkTarget::CustodyUndertaking,
        statement: "UPDATE custody_assignments SET acknowledged_at = now(), acknowledged_via = 'EMPLOYEE', \
                    undertaking_id = $1::uuid WHERE tenant_id = $2 AND id = (SELECT id FROM custody_assignments \
                    WHERE tenant_id = $2 AND status = 'OPEN' AND acknowledged_at IS NULL ORDER BY id LIMIT 1)",
    },
    FkProbe {
        constraint: "public.custody_assignments.custody_assignments_request_fk",
        target: FkTarget::CustodyRequest,
        statement: "WITH a AS (INSERT INTO custody_assets (tenant_id, asset_code, category, name) \
                    VALUES ($2, 'probe_' || left(md5(random()::text), 10), 'KEY', 'probe') RETURNING id) \
                    INSERT INTO custody_assignments (tenant_id, asset_id, employee_id, assigned_on, condition_out, request_id) \
                    SELECT $2, a.id, e.id, DATE '2026-02-01', 'GOOD', $1::uuid FROM a, employees e \
                    WHERE e.tenant_id = $2 LIMIT 1",
    },
    FkProbe {
        constraint: "public.custody_undertakings.custody_undertakings_created_by_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO custody_undertakings (tenant_id, version, text_ar, text_en, created_by_membership_id) \
                    VALUES ($2, 100000, 'probe text ar', 'probe text en', $1::uuid)",
    },
    FkProbe {
        constraint: "public.custody_requests.custody_requests_employee_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO custody_requests (tenant_id, employee_id, kind, type_id, wanted_on, requested_by_membership_id) \
                    SELECT $2, $1::uuid, 'ISSUE', id, DATE '2027-01-01', $3 FROM custody_types WHERE tenant_id = $2 \
                    ORDER BY id LIMIT 1",
    },
    FkProbe {
        constraint: "public.custody_requests.custody_requests_type_fk",
        target: FkTarget::CustodyType,
        statement: "INSERT INTO custody_requests (tenant_id, employee_id, kind, type_id, wanted_on, requested_by_membership_id) \
                    SELECT $2, id, 'ISSUE', $1::uuid, DATE '2027-01-01', $3 FROM employees WHERE tenant_id = $2 \
                    ORDER BY id LIMIT 1",
    },
    FkProbe {
        constraint: "public.custody_requests.custody_requests_assignment_fk",
        target: FkTarget::CustodyAssignment,
        statement: "INSERT INTO custody_requests (tenant_id, employee_id, kind, assignment_id, wanted_on, \
                    requested_by_membership_id) SELECT $2, id, 'RETURN', $1::uuid, DATE '2027-01-01', $3 \
                    FROM employees WHERE tenant_id = $2 ORDER BY id LIMIT 1",
    },
    FkProbe {
        constraint: "public.custody_requests.custody_requests_approval_fk",
        target: FkTarget::ApprovalRequest,
        statement: "UPDATE custody_requests SET approval_request_id = $1::uuid WHERE tenant_id = $2 \
                    AND id = (SELECT id FROM custody_requests WHERE tenant_id = $2 ORDER BY id LIMIT 1)",
    },
    FkProbe {
        constraint: "public.custody_requests.custody_requests_requested_by_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO custody_requests (tenant_id, employee_id, kind, type_id, wanted_on, requested_by_membership_id) \
                    SELECT $2, e.id, 'ISSUE', t.id, DATE '2027-01-01', $1::uuid FROM employees e, custody_types t \
                    WHERE e.tenant_id = $2 AND t.tenant_id = $2 ORDER BY e.id, t.id LIMIT 1",
    },
    // T-0154 B3 damage cases; the fixture has one that is not decided.
    FkProbe {
        constraint: "public.custody_damage_cases.custody_damage_cases_assignment_fk",
        target: FkTarget::CustodyAssignment,
        statement: "WITH a AS (INSERT INTO custody_assets (tenant_id, asset_code, category, name) \
                    VALUES ($2, 'probe_' || left(md5(random()::text), 10), 'KEY', 'probe') RETURNING id), \
                    s AS (INSERT INTO custody_assignments (tenant_id, asset_id, employee_id, assigned_on, condition_out) \
                    SELECT $2, a.id, e.id, DATE '2026-02-01', 'GOOD' FROM a, employees e WHERE e.tenant_id = $2 LIMIT 1 \
                    RETURNING id, employee_id) \
                    INSERT INTO custody_damage_cases (tenant_id, assignment_id, employee_id, cause, description, estimated_cost, \
                    opened_by_membership_id) SELECT $2, $1::uuid, s.employee_id, 'DAMAGED', 'probe damage', 1000, $3 FROM s",
    },
    FkProbe {
        constraint: "public.custody_damage_cases.custody_damage_cases_employee_fk",
        target: FkTarget::Employee,
        statement: "WITH a AS (INSERT INTO custody_assets (tenant_id, asset_code, category, name) \
                    VALUES ($2, 'probe_' || left(md5(random()::text), 10), 'KEY', 'probe') RETURNING id), \
                    s AS (INSERT INTO custody_assignments (tenant_id, asset_id, employee_id, assigned_on, condition_out) \
                    SELECT $2, a.id, e.id, DATE '2026-02-01', 'GOOD' FROM a, employees e WHERE e.tenant_id = $2 LIMIT 1 \
                    RETURNING id, employee_id) \
                    INSERT INTO custody_damage_cases (tenant_id, assignment_id, employee_id, cause, description, estimated_cost, \
                    opened_by_membership_id) SELECT $2, s.id, $1::uuid, 'DAMAGED', 'probe damage', 1000, $3 FROM s",
    },
    FkProbe {
        constraint: "public.custody_damage_cases.custody_damage_cases_opened_by_fk",
        target: FkTarget::Membership,
        statement: "WITH a AS (INSERT INTO custody_assets (tenant_id, asset_code, category, name) \
                    VALUES ($2, 'probe_' || left(md5(random()::text), 10), 'KEY', 'probe') RETURNING id), \
                    s AS (INSERT INTO custody_assignments (tenant_id, asset_id, employee_id, assigned_on, condition_out) \
                    SELECT $2, a.id, e.id, DATE '2026-02-01', 'GOOD' FROM a, employees e WHERE e.tenant_id = $2 LIMIT 1 \
                    RETURNING id, employee_id) \
                    INSERT INTO custody_damage_cases (tenant_id, assignment_id, employee_id, cause, description, estimated_cost, \
                    opened_by_membership_id) SELECT $2, s.id, s.employee_id, 'DAMAGED', 'probe damage', 1000, $1::uuid FROM s",
    },
    FkProbe {
        constraint: "public.custody_damage_cases.custody_damage_cases_decided_by_fk",
        target: FkTarget::Membership,
        statement: "UPDATE custody_damage_cases SET status = 'NOT_CHARGED', decided_at = now(), \
                    decided_by_membership_id = $1::uuid, decision_reason = 'probe', closed_at = now() WHERE tenant_id = $2 \
                    AND id = (SELECT id FROM custody_damage_cases WHERE tenant_id = $2 AND status = 'OPEN' ORDER BY id LIMIT 1)",
    },
    FkProbe {
        constraint: "public.custody_damage_cases.custody_damage_cases_closed_by_fk",
        target: FkTarget::Membership,
        statement: "UPDATE custody_damage_cases SET status = 'NOT_CHARGED', decided_at = now(), \
                    decided_by_membership_id = $3, decision_reason = 'probe', closed_at = now(), \
                    closed_by_membership_id = $1::uuid WHERE tenant_id = $2 \
                    AND id = (SELECT id FROM custody_damage_cases WHERE tenant_id = $2 AND status = 'OPEN' ORDER BY id LIMIT 1)",
    },
    FkProbe {
        constraint: "public.custody_damage_cases.custody_damage_cases_answered_by_fk",
        target: FkTarget::Membership,
        statement: "UPDATE custody_damage_cases SET status = 'CHARGED', decided_at = now(), decided_by_membership_id = $3, \
                    decision_reason = 'probe', charge_amount = 1000, due_amount = 1000, recovery = 'PAYROLL', \
                    objection_deadline = DATE '2027-01-01', deduct_month = DATE '2027-02-01', objection_status = 'REJECTED', \
                    objection_text = 'probe', objected_at = now(), answered_at = now(), \
                    answered_by_membership_id = $1::uuid, answer_reason = 'probe' WHERE tenant_id = $2 \
                    AND id = (SELECT id FROM custody_damage_cases WHERE tenant_id = $2 AND status = 'OPEN' ORDER BY id LIMIT 1)",
    },
    FkProbe {
        constraint: "public.custody_damage_cases.custody_damage_cases_told_by_fk",
        target: FkTarget::Membership,
        statement: "UPDATE custody_damage_cases SET status = 'CHARGED', decided_at = now(), decided_by_membership_id = $3, \
                    decision_reason = 'probe', charge_amount = 1000, due_amount = 1000, recovery = 'DIRECT', \
                    told_on = DATE '2026-12-01', told_via = 'SIGNED_PAPER', told_recorded_by_membership_id = $1::uuid, \
                    court_deadline = DATE '2026-12-22', objection_deadline = DATE '2026-12-31' WHERE tenant_id = $2 \
                    AND id = (SELECT id FROM custody_damage_cases WHERE tenant_id = $2 AND status = 'OPEN' ORDER BY id LIMIT 1)",
    },
    FkProbe {
        constraint: "public.custody_damage_cases.custody_damage_cases_run_fk",
        target: FkTarget::PayrollRun,
        statement: "UPDATE custody_damage_cases SET status = 'CHARGED', decided_at = now(), decided_by_membership_id = $3, \
                    decision_reason = 'probe', charge_amount = 1000, due_amount = 1000, recovery = 'PAYROLL', \
                    objection_deadline = DATE '2027-01-01', deduct_month = DATE '2027-02-01', held_amount = 10, payroll_run_id = $1::uuid WHERE tenant_id = $2 \
                    AND id = (SELECT id FROM custody_damage_cases WHERE tenant_id = $2 AND status = 'OPEN' ORDER BY id LIMIT 1)",
    },
    FkProbe {
        constraint: "public.discipline_violations.discipline_violations_employee_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO discipline_violations (tenant_id, employee_id, violation_code, occurred_on, discovered_on, \
                    prior_count, occurrence, penalty_kind, daily_wage, deduction_amount, investigation_notes) \
                    VALUES ($2, $1::uuid, 'probe', DATE '2026-03-01', DATE '2026-03-01', 0, 1, 'WRITTEN_WARNING', 0, 0, 'probe')",
    },
    FkProbe {
        constraint: "public.discipline_violations.discipline_violations_approval_fk",
        target: FkTarget::ApprovalRequest,
        statement: "UPDATE discipline_violations SET approval_request_id = $1::uuid WHERE tenant_id = $2 \
                    AND id = (SELECT id FROM discipline_violations WHERE tenant_id = $2 \
                    AND status = 'PENDING_APPROVAL' ORDER BY id LIMIT 1)",
    },
    FkProbe {
        constraint: "public.discipline_violations.discipline_violations_run_fk",
        target: FkTarget::PayrollRun,
        statement: "UPDATE discipline_violations SET payroll_run_id = $1::uuid WHERE tenant_id = $2 \
                    AND id = (SELECT id FROM discipline_violations WHERE tenant_id = $2 \
                    AND status = 'PENDING_APPROVAL' ORDER BY id LIMIT 1)",
    },
    // T-0142: the recorder, the employee's statement and his objection.
    FkProbe {
        constraint: "public.discipline_violations.discipline_violations_recorded_by_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO discipline_violations (tenant_id, employee_id, violation_code, occurred_on, discovered_on, \
                    prior_count, occurrence, penalty_kind, daily_wage, deduction_amount, investigation_notes, \
                    recorded_by_membership_id) \
                    SELECT $2, e.id, 'probe', DATE '2026-03-01', DATE '2026-03-01', 0, 1, 'WRITTEN_WARNING', 0, 0, 'probe', \
                    $1::uuid FROM employees e WHERE e.tenant_id = $2 LIMIT 1",
    },
    // T-0327: who told him. Only the api writes it, once, with the day his time to answer ends.
    FkProbe {
        constraint: "public.discipline_violations.discipline_violations_told_by_fk",
        target: FkTarget::Membership,
        statement: "UPDATE discipline_violations SET told_at = now(), told_by_membership_id = $1::uuid, \
                    statement_due_on = DATE '2026-03-07' WHERE tenant_id = $2 AND $3::uuid IS NOT NULL \
                    AND id = (SELECT id FROM discipline_violations WHERE tenant_id = $2 AND tell_by_task \
                    AND told_at IS NULL AND status = 'PENDING_APPROVAL' ORDER BY id LIMIT 1)",
    },
    FkProbe {
        constraint: "public.discipline_violation_responses.discipline_violation_responses_violation_fk",
        target: FkTarget::Violation,
        statement: "INSERT INTO discipline_violation_responses (tenant_id, violation_id, employee_id, acknowledged_at) \
                    SELECT $2, $1::uuid, e.id, now() FROM employees e WHERE e.tenant_id = $2 LIMIT 1",
    },
    FkProbe {
        constraint: "public.discipline_violation_responses.discipline_violation_responses_employee_fk",
        target: FkTarget::Employee,
        statement: "WITH v AS (INSERT INTO discipline_violations (tenant_id, employee_id, violation_code, occurred_on, discovered_on, \
                    prior_count, occurrence, penalty_kind, daily_wage, deduction_amount, investigation_notes) \
                    SELECT $2, e.id, 'probe', DATE '2026-03-01', DATE '2026-03-01', 0, 1, 'WRITTEN_WARNING', 0, 0, 'probe' \
                    FROM employees e WHERE e.tenant_id = $2 LIMIT 1 RETURNING id, employee_id) \
                    INSERT INTO discipline_violation_responses (tenant_id, violation_id, employee_id, acknowledged_at) \
                    SELECT $2, v.id, $1::uuid, now() FROM v",
    },
    FkProbe {
        constraint: "public.discipline_objections.discipline_objections_violation_fk",
        target: FkTarget::Violation,
        statement: "INSERT INTO discipline_objections (tenant_id, violation_id, employee_id, filed_by_membership_id, text, \
                    objection_deadline, answer_due_on) \
                    SELECT $2, $1::uuid, e.id, m.id, 'probe', DATE '2026-12-31', DATE '2027-01-15' \
                    FROM employees e, user_memberships m WHERE e.tenant_id = $2 AND m.tenant_id = $2 LIMIT 1",
    },
    FkProbe {
        constraint: "public.discipline_objections.discipline_objections_employee_fk",
        target: FkTarget::Employee,
        statement: "WITH v AS (INSERT INTO discipline_violations (tenant_id, employee_id, violation_code, occurred_on, discovered_on, \
                    prior_count, occurrence, penalty_kind, daily_wage, deduction_amount, investigation_notes) \
                    SELECT $2, e.id, 'probe', DATE '2026-03-01', DATE '2026-03-01', 0, 1, 'WRITTEN_WARNING', 0, 0, 'probe' \
                    FROM employees e WHERE e.tenant_id = $2 LIMIT 1 RETURNING id, employee_id) \
                    INSERT INTO discipline_objections (tenant_id, violation_id, employee_id, filed_by_membership_id, text, \
                    objection_deadline, answer_due_on) \
                    SELECT $2, v.id, $1::uuid, m.id, 'probe', DATE '2026-12-31', DATE '2027-01-15' \
                    FROM v, user_memberships m WHERE m.tenant_id = $2 LIMIT 1",
    },
    FkProbe {
        constraint: "public.discipline_objections.discipline_objections_filed_by_fk",
        target: FkTarget::Membership,
        statement: "WITH v AS (INSERT INTO discipline_violations (tenant_id, employee_id, violation_code, occurred_on, discovered_on, \
                    prior_count, occurrence, penalty_kind, daily_wage, deduction_amount, investigation_notes) \
                    SELECT $2, e.id, 'probe', DATE '2026-03-01', DATE '2026-03-01', 0, 1, 'WRITTEN_WARNING', 0, 0, 'probe' \
                    FROM employees e WHERE e.tenant_id = $2 LIMIT 1 RETURNING id, employee_id) \
                    INSERT INTO discipline_objections (tenant_id, violation_id, employee_id, filed_by_membership_id, text, \
                    objection_deadline, answer_due_on) \
                    SELECT $2, v.id, v.employee_id, $1::uuid, 'probe', DATE '2026-12-31', DATE '2027-01-15' FROM v",
    },
    FkProbe {
        constraint: "public.discipline_objections.discipline_objections_decided_by_fk",
        target: FkTarget::Membership,
        statement: "UPDATE discipline_objections SET status = 'REJECTED', decided_at = now(), decision_reason = 'probe', \
                    decided_by_membership_id = $1::uuid WHERE tenant_id = $2 \
                    AND id = (SELECT id FROM discipline_objections WHERE tenant_id = $2 \
                    AND status = 'SUBMITTED' ORDER BY id LIMIT 1)",
    },
    FkProbe {
        constraint: "public.discipline_objections.discipline_objections_refund_run_fk",
        target: FkTarget::PayrollRun,
        statement: "UPDATE discipline_objections SET refund_run_id = $1::uuid WHERE tenant_id = $2 \
                    AND id = (SELECT id FROM discipline_objections WHERE tenant_id = $2 \
                    AND status = 'SUBMITTED' ORDER BY id LIMIT 1)",
    },
    // T-0299: the exemption and the report.
    FkProbe {
        constraint: "public.discipline_exemptions.discipline_exemptions_violation_fk",
        target: FkTarget::Violation,
        statement: "INSERT INTO discipline_exemptions (tenant_id, violation_id, employee_id, reason, exempted_by_membership_id, \
                    given_up_amount, taken_amount) \
                    SELECT $2, $1::uuid, e.id, 'probe reason', m.id, 0, 0 \
                    FROM employees e, user_memberships m WHERE e.tenant_id = $2 AND m.tenant_id = $2 LIMIT 1",
    },
    FkProbe {
        constraint: "public.discipline_exemptions.discipline_exemptions_employee_fk",
        target: FkTarget::Employee,
        statement: "WITH v AS (INSERT INTO discipline_violations (tenant_id, employee_id, violation_code, occurred_on, discovered_on, \
                    prior_count, occurrence, penalty_kind, daily_wage, deduction_amount, investigation_notes) \
                    SELECT $2, e.id, 'probe', DATE '2026-03-01', DATE '2026-03-01', 0, 1, 'WRITTEN_WARNING', 0, 0, 'probe' \
                    FROM employees e WHERE e.tenant_id = $2 LIMIT 1 RETURNING id) \
                    INSERT INTO discipline_exemptions (tenant_id, violation_id, employee_id, reason, exempted_by_membership_id, \
                    given_up_amount, taken_amount) \
                    SELECT $2, v.id, $1::uuid, 'probe reason', m.id, 0, 0 \
                    FROM v, user_memberships m WHERE m.tenant_id = $2 LIMIT 1",
    },
    FkProbe {
        constraint: "public.discipline_exemptions.discipline_exemptions_exempted_by_fk",
        target: FkTarget::Membership,
        statement: "WITH v AS (INSERT INTO discipline_violations (tenant_id, employee_id, violation_code, occurred_on, discovered_on, \
                    prior_count, occurrence, penalty_kind, daily_wage, deduction_amount, investigation_notes) \
                    SELECT $2, e.id, 'probe', DATE '2026-03-01', DATE '2026-03-01', 0, 1, 'WRITTEN_WARNING', 0, 0, 'probe' \
                    FROM employees e WHERE e.tenant_id = $2 LIMIT 1 RETURNING id, employee_id) \
                    INSERT INTO discipline_exemptions (tenant_id, violation_id, employee_id, reason, exempted_by_membership_id, \
                    given_up_amount, taken_amount) \
                    SELECT $2, v.id, v.employee_id, 'probe reason', $1::uuid, 0, 0 FROM v",
    },
    FkProbe {
        constraint: "public.discipline_exemptions.discipline_exemptions_refund_run_fk",
        target: FkTarget::PayrollRun,
        statement: "UPDATE discipline_exemptions SET refund_run_id = $1::uuid WHERE tenant_id = $2 \
                    AND id = (SELECT id FROM discipline_exemptions WHERE tenant_id = $2 ORDER BY id LIMIT 1)",
    },
    FkProbe {
        constraint: "public.discipline_reports.discipline_reports_employee_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO discipline_reports (tenant_id, employee_id, violation_code, occurred_on, reported_on, description, \
                    reported_by_membership_id) \
                    SELECT $2, $1::uuid, 'probe', DATE '2026-03-01', DATE '2026-03-01', 'probe', m.id \
                    FROM user_memberships m WHERE m.tenant_id = $2 LIMIT 1",
    },
    FkProbe {
        constraint: "public.discipline_reports.discipline_reports_reported_by_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO discipline_reports (tenant_id, employee_id, violation_code, occurred_on, reported_on, description, \
                    reported_by_membership_id) \
                    SELECT $2, e.id, 'probe', DATE '2026-03-01', DATE '2026-03-01', 'probe', $1::uuid \
                    FROM employees e WHERE e.tenant_id = $2 LIMIT 1",
    },
    FkProbe {
        constraint: "public.discipline_reports.discipline_reports_approval_fk",
        target: FkTarget::ApprovalRequest,
        statement: "UPDATE discipline_reports SET approval_request_id = $1::uuid WHERE tenant_id = $2 \
                    AND id = (SELECT id FROM discipline_reports WHERE tenant_id = $2 AND status = 'PENDING' ORDER BY id LIMIT 1)",
    },
    FkProbe {
        constraint: "public.discipline_reports.discipline_reports_violation_fk",
        target: FkTarget::Violation,
        statement: "UPDATE discipline_reports SET status = 'APPROVED', decided_at = now(), violation_id = $1::uuid \
                    WHERE tenant_id = $2 \
                    AND id = (SELECT id FROM discipline_reports WHERE tenant_id = $2 AND status = 'PENDING' ORDER BY id LIMIT 1)",
    },
    // T-0119 today tables (A's own alert next to the attacked membership FK).
    FkProbe {
        constraint: "public.today_alerts.today_alerts_employee_fk",
        target: FkTarget::Employee,
        statement: "INSERT INTO today_alerts (tenant_id, kind, threshold_days, employee_id, subject_id, due_date) \
                    VALUES ($2, 'CONTRACT_ENDING', 30, $1::uuid, gen_random_uuid(), DATE '2027-01-01')",
    },
    FkProbe {
        constraint: "public.today_alert_receipts.today_alert_receipts_alert_fk",
        target: FkTarget::TodayAlert,
        statement: "INSERT INTO today_alert_receipts (tenant_id, alert_id, membership_id, read_at) \
                    VALUES ($2, $1::uuid, $3, now())",
    },
    FkProbe {
        constraint: "public.today_alert_receipts.today_alert_receipts_membership_fk",
        target: FkTarget::Membership,
        statement: "WITH a AS (INSERT INTO today_alerts (tenant_id, kind, threshold_days, subject_id, due_date) \
                    VALUES ($2, 'APPROVAL_OVERDUE', 0, gen_random_uuid(), DATE '2026-12-01') RETURNING id) \
                    INSERT INTO today_alert_receipts (tenant_id, alert_id, membership_id, read_at) \
                    SELECT $2, a.id, $1::uuid, now() FROM a",
    },
    // T-0148 tasks.
    FkProbe {
        constraint: "public.task_templates.task_templates_assignee_membership_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO task_templates (tenant_id, name_ar, name_en, title_pattern, assignee_kind, \
                    assignee_membership_id) VALUES ($2, 'x', 'x', 'probe', 'PERSON', $1::uuid)",
    },
    FkProbe {
        constraint: "public.task_templates.task_templates_assignee_role_fk",
        target: FkTarget::RoleId,
        statement: "INSERT INTO task_templates (tenant_id, name_ar, name_en, title_pattern, assignee_kind, \
                    assignee_role_id) VALUES ($2, 'x', 'x', 'probe', 'ROLE', $1::uuid)",
    },
    FkProbe {
        constraint: "public.task_templates.task_templates_created_by_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO task_templates (tenant_id, name_ar, name_en, title_pattern, created_by_membership_id) \
                    VALUES ($2, 'x', 'x', 'probe', $1::uuid)",
    },
    FkProbe {
        constraint: "public.task_rules.task_rules_escalation_role_fk",
        target: FkTarget::RoleId,
        statement: "INSERT INTO task_rules (tenant_id, event_code, name_ar, name_en, lines, escalation_role_id, \
                    escalation_days) VALUES ($2, 'REQUEST_APPROVED', 'x', 'x', '[{}]', $1::uuid, 3)",
    },
    FkProbe {
        constraint: "public.task_rules.task_rules_created_by_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO task_rules (tenant_id, event_code, name_ar, name_en, lines, created_by_membership_id) \
                    VALUES ($2, 'REQUEST_APPROVED', 'x', 'x', '[{}]', $1::uuid)",
    },
    // T-0199: the runs and steps of a rule.
    FkProbe {
        constraint: "public.task_rule_runs.task_rule_runs_rule_fk",
        target: FkTarget::TaskRule,
        statement: "INSERT INTO task_rule_runs (tenant_id, rule_id, event_code, source_ref, outcome, plan) \
                    VALUES ($2, $1::uuid, 'REQUEST_APPROVED', gen_random_uuid(), 'MATCHED', '{}')",
    },
    FkProbe {
        constraint: "public.task_rule_steps.task_rule_steps_run_fk",
        target: FkTarget::TaskRuleRun,
        statement: "INSERT INTO task_rule_steps (tenant_id, run_id, line, outcome) \
                    VALUES ($2, $1::uuid, 1, 'CONDITION_FALSE')",
    },
    FkProbe {
        constraint: "public.task_rule_steps.task_rule_steps_task_fk",
        target: FkTarget::Task,
        statement: "WITH r AS (INSERT INTO task_rules (tenant_id, event_code, name_ar, name_en, lines, enabled) \
                    VALUES ($2, 'REQUEST_APPROVED', 'x', 'x', '[{}]', false) RETURNING id), \
                    u AS (INSERT INTO task_rule_runs (tenant_id, rule_id, event_code, source_ref, outcome, plan) \
                    SELECT $2, id, 'REQUEST_APPROVED', gen_random_uuid(), 'MATCHED', '{}' FROM r RETURNING id) \
                    INSERT INTO task_rule_steps (tenant_id, run_id, line, outcome, task_id) \
                    SELECT $2, id, 1, 'OPENED', $1::uuid FROM u",
    },
    // T-0258 S1 (0113): the rule of an exit plan, and who created the plan (with a rule of A made in the
    // same statement, so the key "one plan per rule" cannot fire before the FK does).
    FkProbe {
        constraint: "public.exit_plans.exit_plans_rule_fk",
        target: FkTarget::TaskRule,
        statement: "INSERT INTO exit_plans (tenant_id, rule_id) VALUES ($2, $1::uuid)",
    },
    FkProbe {
        constraint: "public.exit_plans.exit_plans_created_by_fk",
        target: FkTarget::Membership,
        statement: "WITH r AS (INSERT INTO task_rules (tenant_id, event_code, name_ar, name_en, lines, enabled) \
                    VALUES ($2, 'EOS_CASE_OPENED', 'x', 'x', '[{}]', false) RETURNING id) \
                    INSERT INTO exit_plans (tenant_id, rule_id, created_by_membership_id) \
                    SELECT $2, id, $1::uuid FROM r",
    },
    // T-0209 (0179): who does a company task and who added it; the path of a rule; what a path opens.
    FkProbe {
        constraint: "public.company_tasks.company_tasks_assignee_membership_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO company_tasks (tenant_id, module, name_ar, name_en, due_days, assignee_kind, \
                    assignee_membership_id) VALUES ($2, 'GENERAL', 'xxx', 'xxx', 3, 'PERSON', $1::uuid)",
    },
    FkProbe {
        constraint: "public.company_tasks.company_tasks_assignee_role_fk",
        target: FkTarget::RoleId,
        statement: "INSERT INTO company_tasks (tenant_id, module, name_ar, name_en, due_days, assignee_kind, \
                    assignee_role_id) VALUES ($2, 'GENERAL', 'xxx', 'xxx', 3, 'ROLE', $1::uuid)",
    },
    FkProbe {
        constraint: "public.company_tasks.company_tasks_created_by_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO company_tasks (tenant_id, module, name_ar, name_en, due_days, assignee_kind, \
                    assignee_membership_id, created_by_membership_id) \
                    VALUES ($2, 'GENERAL', 'xxx', 'xxx', 3, 'PERSON', $3, $1::uuid)",
    },
    FkProbe {
        constraint: "public.task_rules.task_rules_chain_fk",
        target: FkTarget::ApprovalChain,
        statement: "INSERT INTO task_rules (tenant_id, event_code, name_ar, name_en, lines, chain_id) \
                    VALUES ($2, 'REQUEST_CHAIN_APPROVED', 'x', 'x', '[]', $1::uuid)",
    },
    FkProbe {
        constraint: "public.approval_chain_tasks.approval_chain_tasks_rule_fk",
        target: FkTarget::TaskRule,
        statement: "WITH c AS (INSERT INTO company_tasks (tenant_id, module, name_ar, name_en, due_days, assignee_kind, \
                    assignee_membership_id) VALUES ($2, 'GENERAL', 'xxx', 'xxx', 3, 'PERSON', $3) RETURNING id) \
                    INSERT INTO approval_chain_tasks (tenant_id, rule_id, company_task_id, position) \
                    SELECT $2, $1::uuid, id, 0 FROM c",
    },
    FkProbe {
        constraint: "public.approval_chain_tasks.approval_chain_tasks_task_fk",
        target: FkTarget::CompanyTask,
        statement: "WITH r AS (INSERT INTO task_rules (tenant_id, event_code, name_ar, name_en, lines, enabled) \
                    VALUES ($2, 'REQUEST_APPROVED', 'x', 'x', '[{}]', false) RETURNING id) \
                    INSERT INTO approval_chain_tasks (tenant_id, rule_id, company_task_id, position) \
                    SELECT $2, id, $1::uuid, 0 FROM r",
    },
    FkProbe {
        constraint: "public.task_series.task_series_creator_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO task_series (tenant_id, creator_membership_id, frequency, next_due_on, lead_days) \
                    VALUES ($2, $1::uuid, 'DAILY', DATE '2026-12-31', 3)",
    },
    FkProbe {
        constraint: "public.tasks.tasks_subject_fk",
        target: FkTarget::Employee,
        statement: task_probe!("subject_employee_id", "$1::uuid"),
    },
    FkProbe {
        constraint: "public.tasks.tasks_requester_fk",
        target: FkTarget::Membership,
        statement: task_probe!("requester_membership_id", "$1::uuid"),
    },
    FkProbe {
        constraint: "public.tasks.tasks_creator_fk",
        target: FkTarget::Membership,
        statement: concat!(
            "INSERT INTO tasks (tenant_id, number, title, source, creator_membership_id, assignee_membership_id, \
             proof_mode) VALUES ($2, ",
            task_number!(),
            ", 'probe', 'MANUAL', $1::uuid, $3, 'SELF')"
        ),
    },
    FkProbe {
        constraint: "public.tasks.tasks_assignee_fk",
        target: FkTarget::Membership,
        statement: concat!(
            "INSERT INTO tasks (tenant_id, number, title, source, creator_membership_id, assignee_membership_id, \
             proof_mode) VALUES ($2, ",
            task_number!(),
            ", 'probe', 'MANUAL', $3, $1::uuid, 'SELF')"
        ),
    },
    FkProbe {
        constraint: "public.tasks.tasks_rule_fk",
        target: FkTarget::TaskRule,
        statement: concat!(
            "INSERT INTO tasks (tenant_id, number, title, source, rule_id, rule_line, source_ref, \
             assignee_membership_id, proof_mode) VALUES ($2, ",
            task_number!(),
            ", 'probe', 'REQUEST', $1::uuid, 0, gen_random_uuid(), $3, 'SELF')"
        ),
    },
    FkProbe {
        constraint: "public.tasks.tasks_template_fk",
        target: FkTarget::TaskTemplate,
        statement: task_probe!("template_id", "$1::uuid"),
    },
    FkProbe {
        constraint: "public.tasks.tasks_series_fk",
        target: FkTarget::TaskSeries,
        statement: task_probe!("series_id", "$1::uuid"),
    },
    FkProbe {
        constraint: "public.tasks.tasks_pool_role_fk",
        target: FkTarget::RoleId,
        statement: task_probe!("pool_role_id", "$1::uuid"),
    },
    FkProbe {
        constraint: "public.tasks.tasks_escalation_role_fk",
        target: FkTarget::RoleId,
        statement: task_probe!("escalation_role_id", "$1::uuid"),
    },
    FkProbe {
        constraint: "public.tasks.tasks_closed_by_fk",
        target: FkTarget::Membership,
        statement: "UPDATE tasks SET closed_by_membership_id = $1::uuid, version = version + 1 \
                    WHERE tenant_id = $2 AND $3::uuid IS NOT NULL",
    },
    FkProbe {
        constraint: "public.task_checklist_items.task_checklist_items_task_fk",
        target: FkTarget::Task,
        statement: "INSERT INTO task_checklist_items (tenant_id, task_id, position, text) \
                    VALUES ($2, $1::uuid, 0, 'probe')",
    },
    FkProbe {
        constraint: "public.task_checklist_items.task_checklist_items_done_by_fk",
        target: FkTarget::Membership,
        statement: concat!(
            task_probe_cte!(),
            "INSERT INTO task_checklist_items (tenant_id, task_id, position, text, done_at, done_by_membership_id) \
             SELECT $2, t.id, 0, 'probe', now(), $1::uuid FROM t"
        ),
    },
    FkProbe {
        constraint: "public.task_comments.task_comments_task_fk",
        target: FkTarget::Task,
        statement: "INSERT INTO task_comments (tenant_id, task_id, author_membership_id, body) \
                    VALUES ($2, $1::uuid, $3, 'probe')",
    },
    FkProbe {
        constraint: "public.task_comments.task_comments_author_fk",
        target: FkTarget::Membership,
        statement: concat!(
            task_probe_cte!(),
            "INSERT INTO task_comments (tenant_id, task_id, author_membership_id, body) \
             SELECT $2, t.id, $1::uuid, 'probe' FROM t"
        ),
    },
    FkProbe {
        constraint: "public.task_events.task_events_task_fk",
        target: FkTarget::Task,
        statement: "INSERT INTO task_events (tenant_id, task_id, kind) VALUES ($2, $1::uuid, 'CREATED')",
    },
    FkProbe {
        constraint: "public.task_events.task_events_actor_fk",
        target: FkTarget::Membership,
        statement: concat!(
            task_probe_cte!(),
            "INSERT INTO task_events (tenant_id, task_id, kind, actor_membership_id) \
             SELECT $2, t.id, 'CREATED', $1::uuid FROM t"
        ),
    },
    FkProbe {
        constraint: "public.task_events.task_events_rule_fk",
        target: FkTarget::TaskRule,
        statement: concat!(
            task_probe_cte!(),
            "INSERT INTO task_events (tenant_id, task_id, kind, rule_id) SELECT $2, t.id, 'CREATED', $1::uuid FROM t"
        ),
    },
    // T-0111 files.
    FkProbe {
        constraint: "public.files.files_uploaded_by_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO files (tenant_id, owner_type, owner_id, file_name, content_type, size_bytes, sha256, \
                    uploaded_by_membership_id) VALUES ($2, 'qa_record', gen_random_uuid(), 'probe.pdf', \
                    'application/pdf', 10, sha256('probe'::bytea), $1::uuid)",
    },
    FkProbe {
        constraint: "public.files.files_removed_by_fk",
        target: FkTarget::Membership,
        statement: "UPDATE files SET status = 'REMOVED', removed_at = now(), removed_by_membership_id = $1::uuid \
                    WHERE tenant_id = $2 AND status <> 'REMOVED' \
                    AND id = (SELECT id FROM files WHERE tenant_id = $2 ORDER BY id LIMIT 1)",
    },
    // T-0244 S4 follow-ups (0107): a payslip file's operation, employee and file.
    FkProbe {
        constraint: "public.payroll_payslip_files.payroll_payslip_files_operation_fk",
        target: FkTarget::AsyncOperation,
        // A new file for each attempt and an (operation, employee) pair with no file yet: both are unique per row, so
        // only the foreign key can refuse, whatever the seed's id order.
        statement: "WITH f AS (INSERT INTO files (tenant_id, owner_type, owner_id, file_name, content_type, size_bytes, \
                    sha256, uploaded_by_membership_id) VALUES ($2, 'qa_record', gen_random_uuid(), 'probe.pdf', \
                    'application/pdf', 10, sha256('probe'::bytea), $3) RETURNING id) \
                    INSERT INTO payroll_payslip_files (tenant_id, operation_id, run_id, employee_id, employee_code, \
                    file_id, owner_ref, run_calculated_at, made_while_locked) \
                    SELECT $2, $1::uuid, gen_random_uuid(), e.id, 'P1', f.id, gen_random_uuid(), now(), false \
                    FROM employees e, f WHERE e.tenant_id = $2 \
                    AND NOT EXISTS (SELECT 1 FROM payroll_payslip_files x WHERE x.tenant_id = $2 \
                    AND x.operation_id = $1::uuid AND x.employee_id = e.id) \
                    ORDER BY e.id LIMIT 1",
    },
    FkProbe {
        constraint: "public.payroll_payslip_files.payroll_payslip_files_employee_fk",
        target: FkTarget::Employee,
        statement: "WITH f AS (INSERT INTO files (tenant_id, owner_type, owner_id, file_name, content_type, size_bytes, \
                    sha256, uploaded_by_membership_id) VALUES ($2, 'qa_record', gen_random_uuid(), 'probe.pdf', \
                    'application/pdf', 10, sha256('probe'::bytea), $3) RETURNING id) \
                    INSERT INTO payroll_payslip_files (tenant_id, operation_id, run_id, employee_id, employee_code, \
                    file_id, owner_ref, run_calculated_at, made_while_locked) \
                    SELECT $2, o.id, gen_random_uuid(), $1::uuid, 'P1', f.id, gen_random_uuid(), now(), false \
                    FROM async_operations o, f WHERE o.tenant_id = $2 \
                    AND NOT EXISTS (SELECT 1 FROM payroll_payslip_files x WHERE x.tenant_id = $2 \
                    AND x.operation_id = o.id AND x.employee_id = $1::uuid) \
                    ORDER BY o.id LIMIT 1",
    },
    FkProbe {
        constraint: "public.payroll_payslip_files.payroll_payslip_files_file_fk",
        target: FkTarget::File,
        statement: "INSERT INTO payroll_payslip_files (tenant_id, operation_id, run_id, employee_id, employee_code, \
                    file_id, owner_ref, run_calculated_at, made_while_locked) \
                    SELECT $2, o.id, gen_random_uuid(), e.id, 'P1', $1::uuid, gen_random_uuid(), now(), false \
                    FROM async_operations o, employees e WHERE o.tenant_id = $2 AND e.tenant_id = $2 \
                    AND NOT EXISTS (SELECT 1 FROM payroll_payslip_files x WHERE x.tenant_id = $2 \
                    AND x.operation_id = o.id AND x.employee_id = e.id) \
                    ORDER BY o.id, e.id LIMIT 1",
    },
    FkProbe {
        constraint: "public.file_links.file_links_file_fk",
        target: FkTarget::File,
        statement: "INSERT INTO file_links (tenant_id, file_id, membership_id, token_hash, expires_at) \
                    VALUES ($2, $1::uuid, $3, sha256('probe'::bytea), now() + interval '1 minute')",
    },
    FkProbe {
        constraint: "public.file_links.file_links_membership_fk",
        target: FkTarget::Membership,
        statement: "INSERT INTO file_links (tenant_id, file_id, membership_id, token_hash, expires_at) \
                    SELECT $2, id, $1::uuid, sha256('probe'::bytea), now() + interval '1 minute' \
                    FROM files WHERE tenant_id = $2 ORDER BY id LIMIT 1",
    },
];

/// The card that will close the `users` FK existence oracle (I-SQL-7 expected-fail test).
pub const USERS_FK_TRACKING_CARD: &str = "T-0093";
