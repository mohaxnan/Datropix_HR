-- SYNTHETIC rows for ONE tenant (T-0048), included by synthetic-seed.sql as app_user with psql
-- variable :n = tenant number (1..3). Ids of tenant-owned rows come from the database defaults
-- (column grants never include `id`, migration 0007). One transaction = one simulated request.

-- Members: primary members of this tenant + every 5th user whose second tenant this is. Written as
-- the owner (still under RLS: FORCE + tenant context): no runtime role may INSERT a membership, only
-- the invite accept door does (ADR-0002 A2.4 rule 1, migration 0011).
\connect datropix app_migrator
BEGIN;
SELECT set_config('app.tenant_id', '00000000-0000-4000-a000-' || lpad(:'n', 12, '0'), true) AS tenant \gset
INSERT INTO user_memberships (tenant_id, user_id, status)
SELECT :'tenant'::uuid,
       ('00000000-0000-4000-b000-' || lpad(g::text, 12, '0'))::uuid,
       CASE WHEN g % 11 = 0 THEN 'suspended' ELSE 'active' END
FROM generate_series(1, 60) AS g
WHERE ((g - 1) % 3) + 1 = :n
   OR (g % 5 = 0 AND (g % 3) + 1 = :n);
COMMIT;

\connect datropix app_user
BEGIN;
SELECT set_config('app.tenant_id', :'tenant', true) AS tenant \gset

-- The five default roles first: membership_roles.role_code is a composite FK to roles (0009).
INSERT INTO roles (tenant_id, code, name_ar, name_en, is_system)
VALUES (:'tenant'::uuid, 'owner', 'المالك', 'Owner', true),
       (:'tenant'::uuid, 'hr_admin', 'مدير الموارد البشرية', 'HR admin', true),
       (:'tenant'::uuid, 'hr_officer', 'أخصائي الموارد البشرية', 'HR officer', true),
       (:'tenant'::uuid, 'manager', 'مدير مباشر', 'Manager', true),
       (:'tenant'::uuid, 'employee', 'موظف', 'Employee', true);

-- Assignments by role_code only: everyone is an employee; every 4th member also hr_admin.
INSERT INTO membership_roles (tenant_id, membership_id, role_code)
SELECT m.tenant_id, m.id, r.code
FROM user_memberships AS m
CROSS JOIN (VALUES ('employee'), ('hr_admin')) AS r(code)
WHERE r.code = 'employee'
   OR right(m.user_id::text, 2)::int % 4 = 0;

-- Notes: 40 per member.
INSERT INTO demo_notes (tenant_id, author_membership_id, body)
SELECT m.tenant_id, m.id, 'Synthetic note ' || :n || '-' || i || ' by ' || right(m.user_id::text, 3)
FROM user_memberships AS m
CROSS JOIN generate_series(1, 40) AS i;

-- Phase 2 schema A (T-0090): one legal entity, a few settings and flags, the synthetic permission
-- codes on the default roles (seeded above), role ids + scopes on the assignments, and audit events.
INSERT INTO legal_entities (tenant_id, name_ar, name_en, unified_number, mhrsd_office_code, mhrsd_sequence,
                            address_city, address_postal_code)
VALUES (:'tenant'::uuid, 'منشأة تجريبية ' || :n, 'Synthetic establishment ' || :n,
        '700000000' || :n, '1', lpad(:'n', 6, '0'), 'Riyadh', '1234' || :n);

INSERT INTO tenant_settings (tenant_id, key, value_type, value)
VALUES (:'tenant'::uuid, 'locale.default_language', 'string', '"ar"'),
       (:'tenant'::uuid, 'session.idle_minutes', 'integer', '30'),
       (:'tenant'::uuid, 'calendar.weekend', 'string_list', '["fri", "sat"]');

INSERT INTO feature_flags (tenant_id, key, enabled, source)
VALUES (:'tenant'::uuid, 'synthetic.feature_a', true, 'PLAN'),
       (:'tenant'::uuid, 'synthetic.feature_b', :n = 2, 'TENANT');

INSERT INTO role_permissions (tenant_id, role_id, permission_code)
SELECT r.tenant_id, r.id, p.code
FROM roles AS r
CROSS JOIN (VALUES ('synthetic.record.read'), ('synthetic.record.write')) AS p(code)
WHERE p.code = 'synthetic.record.read' OR r.code IN ('owner', 'hr_admin');

-- Every 3rd member also manages within the legal entity: role id + LEGAL_ENTITY scope. The
-- assignments above (role_code only, scope SELF by default) stay as release N-1 writes them.
INSERT INTO membership_roles (tenant_id, membership_id, role_code, role_id, scope, scope_legal_entity_id)
SELECT m.tenant_id, m.id, r.code, r.id, 'LEGAL_ENTITY', l.id
FROM user_memberships AS m
JOIN roles AS r ON r.code = 'manager'
CROSS JOIN legal_entities AS l
WHERE right(m.user_id::text, 2)::int % 3 = 0;

INSERT INTO audit_events (tenant_id, actor_kind, actor_user_id, actor_membership_id, action, entity_type,
                          entity_id, after_data, request_id)
SELECT m.tenant_id, 'USER', m.user_id, m.id, 'tenancy.setting.update', 'tenant_setting', s.id,
       jsonb_build_object('key', s.key, 'seq', i),
       ('00000000-0000-4000-d000-' || lpad((i + 100 * :n)::text, 12, '0'))::uuid
FROM user_memberships AS m
JOIN tenant_settings AS s ON s.key = 'session.idle_minutes'
CROSS JOIN generate_series(1, 3) AS i;

-- Invites (T-0091): three per tenant by the first member, the third one cancelled. Expiry relative
-- to the seed time (the column check caps it at 48 h after creation); the drill compares source
-- and restore of the same run, so the fingerprint stays equal.
INSERT INTO user_invites (tenant_id, email, role_codes, token_hash, expires_at, invited_by_membership_id)
SELECT :'tenant'::uuid,
       'invitee-' || :n || '-' || i || '@example.test',
       CASE WHEN i = 1 THEN ARRAY['hr_admin'] ELSE ARRAY['employee'] END,
       sha256(convert_to('synthetic-invite-' || :n || '-' || i, 'UTF8')),
       now() + interval '47 hours',
       (SELECT m.id FROM user_memberships AS m ORDER BY m.user_id LIMIT 1)
FROM generate_series(1, 3) AS i;
UPDATE user_invites SET revoked_at = now() WHERE email = 'invitee-' || :n || '-3@example.test';

-- Jobs: the AFTER INSERT trigger (definer) writes one job_claims row per job.
-- run_at is FIXED and far in the future (year 2999): the seed stays deterministic (same
-- fingerprint every run) and no seeded job ever becomes due, so drill.sh can expect
-- jobs_claim = 0 on the seed whatever the calendar date is. A date-relative value (now() + x)
-- would also work but makes the job rows differ per run; a near date (e.g. 2027) silently
-- breaks the drill once the date passes (claude-qa finding on PR #52).
INSERT INTO jobs (tenant_id, kind, payload, run_at, max_attempts)
SELECT :'tenant'::uuid,
       CASE WHEN i % 2 = 0 THEN 'sync.pull' ELSE 'report.build' END,
       jsonb_build_object('synthetic', true, 'seq', i),
       timestamptz '2999-01-01 00:00:00+00' + i * interval '1 minute',
       CASE WHEN i % 2 = 0 THEN 1 ELSE 3 END
FROM generate_series(1, 25 * :n) AS i;

-- Secrets (T-0109, migration 0014): the tenant KEK reference through its door (the runtime cannot
-- write tenant_keks directly), a rotated field_enc key (v1 decrypt_only, v2 active), one blind_index
-- key, and one named secret with a revoked older version. Key bytes and ciphertexts are SYNTHETIC
-- digests (deterministic, not real key material, nothing decrypts).
SELECT secrets_register_tenant_kek('alias/drill-synthetic-tenant-' || :'n') AS kek \gset
INSERT INTO tenant_data_keys (tenant_id, purpose, version, status, kek_id, wrapped_key)
VALUES (:'tenant'::uuid, 'field_enc', 1, 'active', :'kek',
        sha256(convert_to('synthetic-dek-' || :n || '-field_enc-1', 'UTF8'))
        || sha256(convert_to('synthetic-dek-pad-' || :n || '-1', 'UTF8'))),
       (:'tenant'::uuid, 'blind_index', 1, 'active', :'kek',
        sha256(convert_to('synthetic-dek-' || :n || '-blind_index-1', 'UTF8'))
        || sha256(convert_to('synthetic-dek-pad-' || :n || '-b', 'UTF8')));
UPDATE tenant_data_keys SET status = 'decrypt_only', encryptions = 7 * :n
WHERE purpose = 'field_enc' AND version = 1;
INSERT INTO tenant_data_keys (tenant_id, purpose, version, status, kek_id, wrapped_key)
VALUES (:'tenant'::uuid, 'field_enc', 2, 'active', :'kek',
        sha256(convert_to('synthetic-dek-' || :n || '-field_enc-2', 'UTF8'))
        || sha256(convert_to('synthetic-dek-pad-' || :n || '-2', 'UTF8')));

INSERT INTO tenant_secrets (tenant_id, name, version, status, ciphertext)
VALUES (:'tenant'::uuid, 'connector.synthetic.session', 1, 'active',
        sha256(convert_to('synthetic-secret-' || :n || '-1', 'UTF8'))
        || sha256(convert_to('synthetic-secret-pad-' || :n || '-1', 'UTF8')) || '\x00'::bytea);
UPDATE tenant_secrets SET status = 'revoked', ciphertext = NULL, revoked_at = now()
WHERE name = 'connector.synthetic.session' AND version = 1;
INSERT INTO tenant_secrets (tenant_id, name, version, status, ciphertext)
VALUES (:'tenant'::uuid, 'connector.synthetic.session', 2, 'active',
        sha256(convert_to('synthetic-secret-' || :n || '-2', 'UTF8'))
        || sha256(convert_to('synthetic-secret-pad-' || :n || '-2', 'UTF8')) || '\x00'::bytea);

-- T-0110 job runtime (migration 0013). Deterministic values; nothing becomes due.
-- External-write ledger: one attempt for every 5th run-once 'sync.pull' job (the ledger accepts
-- only max_attempts = 1 jobs); action ids derived from tenant number + job seq.
INSERT INTO job_external_actions (tenant_id, action_request_id, attempt, job_id)
SELECT j.tenant_id,
       ('00000000-0000-4000-c' || lpad(:'n', 3, '0') || '-' || lpad(j.payload->>'seq', 12, '0'))::uuid,
       1, j.id
FROM jobs AS j
WHERE j.kind = 'sync.pull' AND (j.payload->>'seq')::int % 10 = 0;
-- T-0244 S4 (migration 0102): a queued operation on every 10th 'report.build' job, asked by the tenant's first member;
-- keys derived from tenant number + job seq.
INSERT INTO async_operations (tenant_id, kind, idempotency_key, subject_id, requested_by_membership_id, job_id)
SELECT j.tenant_id, j.kind,
       ('00000000-0000-4000-d' || lpad(:'n', 3, '0') || '-' || lpad(j.payload->>'seq', 12, '0'))::uuid,
       j.id,
       (SELECT m.id FROM user_memberships AS m WHERE m.tenant_id = j.tenant_id ORDER BY m.id LIMIT 1),
       j.id
FROM jobs AS j
WHERE j.kind = 'report.build' AND (j.payload->>'seq')::int % 10 = 1;
-- Schedules without a queued occurrence (next_job_id NULL): a restore never adds due jobs.
INSERT INTO job_schedules (tenant_id, name, kind, payload, cron, enabled)
VALUES (:'tenant'::uuid, 'seed.nightly_report', 'report.build', '{"synthetic": true}', '0 2 * * *', true),
       (:'tenant'::uuid, 'seed.weekly_sync', 'sync.pull', '{"synthetic": true}', '30 6 * * 0', false);
-- Outbox: unpublished domain events (ids and codes only; only app_worker may set published_at).
INSERT INTO outbox_events (tenant_id, event_type, payload)
SELECT :'tenant'::uuid, 'seed.thing.created', jsonb_build_object('synthetic', true, 'seq', i)
FROM generate_series(1, 5 * :n) AS i;

-- T-0113 approvals (migration 0016). One type + fallback chain; 2 × n requests by the first
-- membership, each with its SUBMIT history row; one delegation. No step has a due time.
INSERT INTO approval_request_types (tenant_id, code, name_ar, name_en, module)
VALUES (:'tenant'::uuid, 'seed.leave', 'إجازة', 'Leave', 'leave');
INSERT INTO approval_chains (tenant_id, request_type_id, name, priority, steps)
SELECT t.tenant_id, t.id, 'Fallback', 0,
       '[{"actor": "ROLE", "role_code": "hr_admin", "sla_days": 0, "on_timeout": "ESCALATE"}]'
FROM approval_request_types AS t;
INSERT INTO approval_requests (tenant_id, request_type_id, requester_membership_id, subject_ref, chain_id,
                               chain_version, steps, current_step, assignee_role_code, facts)
SELECT c.tenant_id, c.request_type_id, m.id, m.id, c.id, 1, c.steps, 1, 'hr_admin', jsonb_build_object('days', i)
FROM approval_chains AS c,
     (SELECT id FROM user_memberships ORDER BY user_id LIMIT 1) AS m,
     generate_series(1, 2 * :n) AS i;
INSERT INTO approval_history (tenant_id, request_id, round, step, event, actor_membership_id)
SELECT r.tenant_id, r.id, 1, 1, 'SUBMIT', r.requester_membership_id FROM approval_requests AS r;
INSERT INTO approval_delegations (tenant_id, from_membership_id, to_membership_id, starts_on, ends_on,
                                  created_by_membership_id)
SELECT :'tenant'::uuid, m.id, m.id, DATE '2026-12-01', DATE '2026-12-31', m.id
FROM (SELECT id FROM user_memberships ORDER BY user_id LIMIT 1) AS m;
-- T-0147 request designer (migration 0034): the seed type's first form version (draft, synthetic labels).
INSERT INTO approval_form_versions (tenant_id, request_type_id, version, fields, created_by_membership_id)
SELECT t.tenant_id, t.id, 1,
       '[{"key": "f1", "field_type": "YES_NO", "label_ar": "سؤال", "label_en": "Question"}]', m.id
FROM approval_request_types AS t, (SELECT id FROM user_memberships ORDER BY user_id LIMIT 1) AS m;
-- T-0117 people: one unit, one position, 5 employees (no identity numbers), their documents,
-- contracts and HIRE events. Invented names only.
INSERT INTO org_units (tenant_id, code, name_ar, name_en)
VALUES (:'tenant'::uuid, 'SEED', 'وحدة تجريبية', 'Synthetic unit');
INSERT INTO positions (tenant_id, title_ar, title_en, ssco_code)
VALUES (:'tenant'::uuid, 'وظيفة تجريبية', 'Synthetic position', '2512');
INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, family_name_en,
                       nationality, gender, hire_date, legal_entity_id, org_unit_id, position_id)
SELECT :'tenant'::uuid, 'SEED-' || i, 'موظف', 'تجريبي', 'Synthetic', 'Employee ' || i, 'SAU', 'MALE',
       DATE '2026-01-01', l.id, u.id, p.id
FROM generate_series(1, 5) AS i
CROSS JOIN (SELECT id FROM legal_entities WHERE tenant_id = :'tenant'::uuid LIMIT 1) AS l
CROSS JOIN (SELECT id FROM org_units WHERE tenant_id = :'tenant'::uuid) AS u
CROSS JOIN (SELECT id FROM positions WHERE tenant_id = :'tenant'::uuid) AS p;
INSERT INTO identity_documents (tenant_id, employee_id, document_type, expiry_date)
SELECT tenant_id, id, 'NATIONAL_ID', DATE '2030-01-01' FROM employees WHERE tenant_id = :'tenant'::uuid;
INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, weekly_hours, basic_salary)
SELECT tenant_id, id, 'INDEFINITE', DATE '2026-01-01', 48, 800000 FROM employees WHERE tenant_id = :'tenant'::uuid;
INSERT INTO employment_events (tenant_id, employee_id, event_type, effective_date)
SELECT tenant_id, id, 'HIRE', DATE '2026-01-01' FROM employees WHERE tenant_id = :'tenant'::uuid;
-- T-0278 S0 (migrations 0125, 0126): a salary change per contract, after its first day (2026-01-01); it took an allowance away.
INSERT INTO contract_pay_changes (tenant_id, contract_id, change_no, effective_from, basic_salary, housing_allowance, other_allowances,
                                  reason, ended_allowances, history_event_id, created_by_membership_id)
SELECT c.tenant_id, c.id, 1, DATE '2026-06-01', 850000, 0, 0, 'Synthetic reason', '{"TRANSPORT": "2026-12-31"}',
       (SELECT e.id FROM employment_events AS e WHERE e.tenant_id = c.tenant_id AND e.employee_id = c.employee_id ORDER BY e.id LIMIT 1),
       (SELECT m.id FROM user_memberships AS m WHERE m.tenant_id = c.tenant_id ORDER BY m.id LIMIT 1)
FROM contracts AS c WHERE c.tenant_id = :'tenant'::uuid;
-- T-0211 S1 (migration 0094): one probation end to decide per contract, with the opinion heard.
INSERT INTO contract_reviews (tenant_id, employee_id, contract_id, subject, stage, due_date, opinion, opinion_at)
SELECT tenant_id, employee_id, id, 'PROBATION_END', 0, DATE '2026-03-31', 'CONFIRM', now()
FROM contracts WHERE tenant_id = :'tenant'::uuid;
-- T-0249 S1 (migration 0086): a business unit managed by the first employee, two grades; everybody in both.
INSERT INTO business_units (tenant_id, code, name_ar, name_en, manager_employee_id)
SELECT tenant_id, 'BU1', 'وحدة عمل اصطناعية', 'Synthetic business unit', id
FROM employees WHERE tenant_id = :'tenant'::uuid ORDER BY employee_code LIMIT 1;
INSERT INTO grades (tenant_id, code, name_ar, name_en, sort_order)
VALUES (:'tenant'::uuid, 'G1', 'الدرجة الأولى', 'Grade one', 1),
       (:'tenant'::uuid, 'G2', 'الدرجة الثانية', 'Grade two', 2);
UPDATE employees SET business_unit_id = (SELECT id FROM business_units WHERE tenant_id = :'tenant'::uuid),
                     grade_id = (SELECT id FROM grades WHERE tenant_id = :'tenant'::uuid AND code = 'G1')
WHERE tenant_id = :'tenant'::uuid;
-- T-0200 employee file (migration 0046): a location, a row per employee in each part, a waiting change each.
INSERT INTO work_locations (tenant_id, code, name_ar, name_en, city)
VALUES (:'tenant'::uuid, 'HQ', 'موقع تجريبي', 'Synthetic location', 'Riyadh');
-- T-0249 S2 (migration 0089): an area managed by the first employee, the location under it in its own time zone.
INSERT INTO areas (tenant_id, code, name_ar, name_en, country, manager_employee_id)
SELECT tenant_id, 'CENTRAL', 'المنطقة الوسطى', 'Central area', 'SAU', id
FROM employees WHERE tenant_id = :'tenant'::uuid ORDER BY employee_code LIMIT 1;
UPDATE work_locations SET area_id = (SELECT id FROM areas WHERE tenant_id = :'tenant'::uuid), time_zone = 'Asia/Riyadh'
WHERE tenant_id = :'tenant'::uuid;
INSERT INTO employee_private_details (tenant_id, employee_id)
SELECT tenant_id, id FROM employees WHERE tenant_id = :'tenant'::uuid;
INSERT INTO employee_emergency_contacts (tenant_id, employee_id, call_order, relationship)
SELECT tenant_id, id, 1, 'SIBLING' FROM employees WHERE tenant_id = :'tenant'::uuid;
INSERT INTO employee_dependants (tenant_id, employee_id, relationship, purposes)
SELECT tenant_id, id, 'SON', '{MEDICAL_INSURANCE}' FROM employees WHERE tenant_id = :'tenant'::uuid;
INSERT INTO employee_qualifications (tenant_id, employee_id, level, subject)
SELECT tenant_id, id, 'BACHELOR', 'Synthetic subject' FROM employees WHERE tenant_id = :'tenant'::uuid;
-- T-0238 (migration 0069): a company field of each category and the employees' values.
INSERT INTO employee_field_definitions (tenant_id, field_type, category, label_ar, label_en, position, options)
VALUES (:'tenant'::uuid, 'SINGLE_CHOICE', 'JOB', 'مقاس الزي', 'Uniform size', 1,
        '[{"id": "m", "label_ar": "وسط", "label_en": "Medium"}]'::jsonb),
       (:'tenant'::uuid, 'YES_NO', 'PERSONAL', 'مدخن', 'Smoker', 2, '[]'::jsonb);
INSERT INTO employee_field_values (tenant_id, employee_id, field_id, value)
SELECT e.tenant_id, e.id, d.id, CASE d.field_type WHEN 'YES_NO' THEN 'false'::jsonb ELSE '"m"'::jsonb END
FROM employees e JOIN employee_field_definitions d ON d.tenant_id = e.tenant_id WHERE e.tenant_id = :'tenant'::uuid;
INSERT INTO employment_changes (tenant_id, employee_id, effective_date, reason, fields, work_location_id,
                                requested_by_membership_id)
SELECT e.tenant_id, e.id, DATE '2027-01-01', 'Synthetic reason', '{WORK_LOCATION}', l.id, m.id
FROM employees e
JOIN work_locations l ON l.tenant_id = e.tenant_id
CROSS JOIN (SELECT id FROM user_memberships WHERE tenant_id = :'tenant'::uuid ORDER BY id LIMIT 1) AS m
WHERE e.tenant_id = :'tenant'::uuid;
-- T-0210 (migration 0053): one half-entered person (the content is ciphertext, left empty here).
INSERT INTO employee_drafts (tenant_id, created_by_membership_id)
SELECT tenant_id, id FROM user_memberships WHERE tenant_id = :'tenant'::uuid ORDER BY id LIMIT 1;
-- T-0264 S1 (migration 0090): the new-hire form (one field, one paper), the draft's pre-hire space and its paper.
INSERT INTO prehire_form_fields (tenant_id, code, required) VALUES (:'tenant'::uuid, 'iban', true);
INSERT INTO prehire_paper_types (tenant_id, name_ar, name_en, required, sort_order)
VALUES (:'tenant'::uuid, 'صورة الهوية', 'ID copy', true, 1);
INSERT INTO prehire_spaces (tenant_id, draft_id, sections, field_codes, required_codes, created_by_membership_id)
SELECT d.tenant_id, d.id, '{BANK,PAPERS}', '{iban}', '{iban}', d.created_by_membership_id
FROM employee_drafts d WHERE d.tenant_id = :'tenant'::uuid;
INSERT INTO prehire_space_papers (tenant_id, space_id, name_ar, name_en, required, sort_order)
SELECT tenant_id, id, 'صورة الهوية', 'ID copy', true, 1 FROM prehire_spaces WHERE tenant_id = :'tenant'::uuid;
-- T-0239 (migration 0070): one saved view of the employee list, shared with the company.
INSERT INTO employee_list_views (tenant_id, owner_membership_id, name, shared, columns, filters, sort_column)
SELECT tenant_id, id, 'Synthetic view', true, '{EMPLOYEE_CODE,NAME_AR,HIRE_DATE}', '{"status": "ACTIVE"}'::jsonb,
       'HIRE_DATE'
FROM user_memberships WHERE tenant_id = :'tenant'::uuid ORDER BY id LIMIT 1;
-- T-0118 leave (migration 0017): one type, two holidays, a balance and one approved request per employee.
INSERT INTO leave_types (tenant_id, code, effective_from, name_ar, name_en, balance_rule, day_count,
                         annual_days, annual_days_after, threshold_years)
VALUES (:'tenant'::uuid, 'annual', DATE '2005-01-01', 'إجازة سنوية', 'Annual leave', 'ACCRUAL', 'WORKING', 21, 30, 5);
INSERT INTO leave_holidays (tenant_id, holiday_date, code, name_ar, name_en)
VALUES (:'tenant'::uuid, DATE '2026-02-22', 'FOUNDING_DAY', 'يوم التأسيس', 'Founding Day'),
       (:'tenant'::uuid, DATE '2026-09-23', 'NATIONAL_DAY', 'اليوم الوطني', 'National Day');
INSERT INTO leave_balances (tenant_id, employee_id, leave_type_code, adjustment_x100, used_x100)
SELECT tenant_id, id, 'annual', 500, 200 FROM employees WHERE tenant_id = :'tenant'::uuid;
INSERT INTO leave_requests (tenant_id, employee_id, leave_type_id, leave_type_code, start_date, end_date, days,
                            pay_breakdown, status, decided_at)
SELECT e.tenant_id, e.id, t.id, t.code, DATE '2026-03-01', DATE '2026-03-02', 2, '[{"days": 2, "pay_bp": 10000}]',
       'APPROVED', now()
FROM employees AS e JOIN leave_types AS t ON t.tenant_id = e.tenant_id WHERE e.tenant_id = :'tenant'::uuid;
-- T-0153 (migration 0184): an approved extension per leave. The earlier version of the leave is kept first:
-- without it the trigger refuses the new last day. The approval request is one of those above.
INSERT INTO leave_requests (tenant_id, employee_id, leave_type_id, leave_type_code, start_date, end_date, days, pay_breakdown,
                            status, decided_at, cancelled_at, cancelled_by_membership_id, cancel_reason, history_of_leave_id)
SELECT tenant_id, employee_id, leave_type_id, leave_type_code, start_date, end_date, days, pay_breakdown, 'CANCELLED', decided_at,
       now(), (SELECT m.id FROM user_memberships AS m WHERE m.tenant_id = :'tenant'::uuid ORDER BY m.id LIMIT 1),
       'Synthetic earlier version', id
FROM leave_requests WHERE tenant_id = :'tenant'::uuid AND status = 'APPROVED';
UPDATE leave_requests SET end_date = DATE '2026-03-03', days = 3, pay_breakdown = '[{"days": 3, "pay_bp": 10000}]', decided_at = now(),
       returned_on = DATE '2026-03-04'
WHERE tenant_id = :'tenant'::uuid AND status = 'APPROVED';
INSERT INTO leave_changes (tenant_id, leave_request_id, employee_id, kind, end_date_before, end_date_after, days_change_x100,
                           approval_request_id, requested_by_membership_id)
SELECT r.tenant_id, r.id, r.employee_id, 'EXTEND', DATE '2026-03-02', DATE '2026-03-03', 100, a.id, a.requester_membership_id
FROM leave_requests AS r, (SELECT id, requester_membership_id FROM approval_requests WHERE tenant_id = :'tenant'::uuid ORDER BY id LIMIT 1) AS a
WHERE r.tenant_id = :'tenant'::uuid AND r.status = 'APPROVED';
UPDATE leave_changes SET status = 'APPROVED', decided_at = now() WHERE tenant_id = :'tenant'::uuid;
-- T-0253 S1 (migration 0112): a half-day request per employee, waiting for approval. `days_x100` is a generated
-- column (50 for a half day): a restore must bring it back from `day_part` and `days`.
INSERT INTO leave_requests (tenant_id, employee_id, leave_type_id, leave_type_code, start_date, end_date, days,
                            pay_breakdown, day_part, part_start_minute, part_end_minute)
SELECT e.tenant_id, e.id, t.id, t.code, DATE '2026-03-10', DATE '2026-03-10', 1, '[{"days": 1, "pay_bp": 10000}]',
       'FIRST_HALF', 480, 720
FROM employees AS e JOIN leave_types AS t ON t.tenant_id = e.tenant_id WHERE e.tenant_id = :'tenant'::uuid;
-- T-0252 S1 (migration 0081): the default annual entitlement (26 days, 30 after 3 years), held by every synthetic employee.
INSERT INTO leave_entitlements (tenant_id, name_ar, name_en, days_per_year, upgrade_after_years, upgrade_days, is_default)
VALUES (:'tenant'::uuid, 'استحقاق اصطناعي', 'Synthetic entitlement', 26, 3, 30, true);
INSERT INTO leave_employee_entitlements (tenant_id, employee_id, entitlement_id, effective_from, days_per_year,
                                         upgrade_after_years, upgrade_days, source)
SELECT e.tenant_id, e.id, x.id, e.hire_date, 26, 3, 30, 'ASSIGNED'
FROM employees AS e JOIN leave_entitlements AS x ON x.tenant_id = e.tenant_id WHERE e.tenant_id = :'tenant'::uuid;
-- T-0252 S3 (migration 0082): calendar leave years for every synthetic employee, and one written year end each.
INSERT INTO leave_employee_balance_years (tenant_id, employee_id, balance_year)
SELECT e.tenant_id, e.id, 'CALENDAR' FROM employees AS e WHERE e.tenant_id = :'tenant'::uuid;
INSERT INTO leave_year_end_lines (tenant_id, employee_id, leave_type_code, year_end, held_x100, kept_x100, lapsed_x100,
                                  rule, cap_days)
SELECT e.tenant_id, e.id, 'annual', DATE '2026-01-01', 3500, 3000, 500, 'CARRY_UP_TO', 30
FROM employees AS e WHERE e.tenant_id = :'tenant'::uuid;
-- T-0116 d669-1 (migration 0083): one HR correction of that year end per synthetic employee.
INSERT INTO leave_year_end_corrections (tenant_id, employee_id, leave_type_code, year_end, lapsed_x100, reason,
                                        corrected_by_membership_id)
SELECT e.tenant_id, e.id, 'annual', DATE '2026-01-01', 0, 'Synthetic correction', m.id
FROM employees AS e
JOIN LATERAL (SELECT id FROM user_memberships WHERE tenant_id = e.tenant_id ORDER BY id LIMIT 1) AS m ON true
WHERE e.tenant_id = :'tenant'::uuid;
-- T-0120 attendance (migration 0019): a default shift, an assignment, two punches and a correction per employee.
INSERT INTO time_shifts (tenant_id, code, name_ar, name_en, start_time, end_time, grace_minutes, work_days, is_default)
VALUES (:'tenant'::uuid, 'DEFAULT', 'الدوام الرسمي', 'Standard shift', TIME '08:00', TIME '17:00', 15, '{7,1,2,3,4}', true);
INSERT INTO time_shift_assignments (tenant_id, shift_id, employee_id, effective_from)
SELECT e.tenant_id, s.id, e.id, DATE '2026-01-01'
FROM employees AS e JOIN time_shifts AS s ON s.tenant_id = e.tenant_id WHERE e.tenant_id = :'tenant'::uuid;
-- T-0144 (migration 0033): the default shift's periods and one special case per employee.
INSERT INTO time_shift_periods (tenant_id, shift_id, weekday, seq, start_time, end_time, ends_next_day)
SELECT s.tenant_id, s.id, d.day, 1, s.start_time, s.end_time, false
FROM time_shifts AS s CROSS JOIN LATERAL unnest(s.work_days) AS d(day) WHERE s.tenant_id = :'tenant'::uuid;
INSERT INTO time_employee_rules (tenant_id, employee_id, punch_exempt, ramadan_reduced, effective_from, reason_code)
SELECT tenant_id, id, false, true, DATE '2026-02-18', 'ARRANGEMENT' FROM employees WHERE tenant_id = :'tenant'::uuid;
INSERT INTO time_punches (tenant_id, employee_id, punched_at, direction, source)
SELECT tenant_id, id, TIMESTAMPTZ '2026-03-03 05:02Z', 'IN', 'IMPORT' FROM employees WHERE tenant_id = :'tenant'::uuid;
INSERT INTO time_punches (tenant_id, employee_id, punched_at, direction, source)
SELECT tenant_id, id, TIMESTAMPTZ '2026-03-03 14:05Z', 'OUT', 'IMPORT' FROM employees WHERE tenant_id = :'tenant'::uuid;
INSERT INTO time_corrections (tenant_id, employee_id, work_date, check_in_at, reason, status, decided_at)
SELECT tenant_id, id, DATE '2026-03-04', TIMESTAMPTZ '2026-03-04 05:00Z', 'Synthetic correction', 'APPROVED', now()
FROM employees WHERE tenant_id = :'tenant'::uuid;
-- T-0207 (migration 0051): hours away inside a work day, approved.
-- T-0237 slice 2 (migration 0111): its kind, its reason kind and the figures shown before the decision.
INSERT INTO time_short_absences (tenant_id, employee_id, work_date, starts_at, ends_at, minutes, month_minutes, reason,
                                 kind, reason_kind, effect)
SELECT tenant_id, id, DATE '2026-03-05', TIMESTAMPTZ '2026-03-05 05:00Z', TIMESTAMPTZ '2026-03-05 06:00Z', 60, 60,
       'Synthetic absence', 'LATE_ARRIVAL', 'PERSONAL',
       '{"before": null, "after": null, "month_excuse_minutes": 0, "month_late_minutes": 0,
         "as_of": "2026-03-05T05:00:00.000Z"}'::jsonb
FROM employees WHERE tenant_id = :'tenant'::uuid;
UPDATE time_short_absences SET status = 'APPROVED', decided_at = now() WHERE tenant_id = :'tenant'::uuid;
-- T-0207 slice 2 (migration 0064): overtime asked for, approved.
INSERT INTO time_overtime_requests (tenant_id, employee_id, work_date, minutes, reason)
SELECT tenant_id, id, DATE '2026-03-05', 60, 'Synthetic overtime' FROM employees WHERE tenant_id = :'tenant'::uuid;
UPDATE time_overtime_requests SET status = 'APPROVED', decided_at = now() WHERE tenant_id = :'tenant'::uuid;
-- T-0237 (migration 0066): a named overtime policy (double pay) covering the tenant's employees.
INSERT INTO time_policies (tenant_id, kind, name, position, applies_to_all, rules)
VALUES (:'tenant'::uuid, 'OVERTIME', 'Synthetic policy', 1, false,
        '{"money": {"enabled": true, "rate": "DOUBLE", "multiplier_bp": 20000}, "time_off_enabled": false,
          "limits": null, "conditions": {"two_punches": false, "full_shift": false}}'::jsonb);
INSERT INTO time_policy_targets (tenant_id, policy_id, employee_id)
SELECT e.tenant_id, p.id, e.id FROM employees e JOIN time_policies p ON p.tenant_id = e.tenant_id
WHERE e.tenant_id = :'tenant'::uuid;
-- T-0242 (migration 0072): a fence on every synthetic location, a location group with them, a location policy
-- (anywhere, browser allowed), one employee's own location policy, and a flagged self-punch with its kept position.
UPDATE work_locations SET latitude = 24.713600, longitude = 46.675300, fence_radius_m = 150, version = version + 1
WHERE tenant_id = :'tenant'::uuid;
INSERT INTO time_punch_location_groups (tenant_id, name_ar, name_en)
VALUES (:'tenant'::uuid, 'مواقع اصطناعية', 'Synthetic sites');
INSERT INTO time_punch_location_group_items (tenant_id, group_id, work_location_id, side)
SELECT g.tenant_id, g.id, l.id, 'BOTH' FROM time_punch_location_groups g JOIN work_locations l ON l.tenant_id = g.tenant_id
WHERE g.tenant_id = :'tenant'::uuid;
INSERT INTO time_policies (tenant_id, kind, name, position, applies_to_all, rules, is_default)
VALUES (:'tenant'::uuid, 'PUNCH_LOCATION', 'Synthetic places', 1, true,
        '{"mode": "ANYWHERE", "channels": ["WEB"], "location_group_id": null}'::jsonb, true);
INSERT INTO time_punch_policy_overrides (tenant_id, employee_id, policy_id, set_by_membership_id)
SELECT e.tenant_id, e.id, p.id, m.id FROM employees e
JOIN time_policies p ON p.tenant_id = e.tenant_id AND p.kind = 'PUNCH_LOCATION'
JOIN LATERAL (SELECT id FROM user_memberships WHERE tenant_id = e.tenant_id ORDER BY id LIMIT 1) m ON true
WHERE e.tenant_id = :'tenant'::uuid ORDER BY e.id LIMIT 1;
INSERT INTO time_punches (tenant_id, employee_id, punched_at, direction, source, location_verdict, distance_m,
                          accuracy_m, flags)
SELECT tenant_id, id, TIMESTAMPTZ '2026-03-06 05:00Z', 'IN', 'SELF_WEB', 'OUTSIDE', 3200, 20, '{OUTSIDE_FENCE}'
FROM employees WHERE tenant_id = :'tenant'::uuid;
INSERT INTO time_punch_positions (tenant_id, punch_id, latitude, longitude, purge_after)
SELECT tenant_id, id, 24.7424, 46.6753, DATE '2026-09-02' FROM time_punches
WHERE tenant_id = :'tenant'::uuid AND source = 'SELF_WEB';
-- T-0255 S1 (0117): those punches are outside every punch window and were accepted for their day.
INSERT INTO time_punch_acceptances (tenant_id, punch_id, work_date, accepted_by_membership_id)
SELECT p.tenant_id, p.id, DATE '2026-03-06', m.id FROM time_punches p
JOIN LATERAL (SELECT id FROM user_memberships WHERE tenant_id = p.tenant_id ORDER BY id LIMIT 1) m ON true
WHERE p.tenant_id = :'tenant'::uuid AND p.source = 'SELF_WEB';
-- T-0242 S4 (0078): every synthetic employee acknowledged the self-punch notice; a manual legal hold on one of them.
INSERT INTO privacy_notice_acks (tenant_id, employee_id, notice_key, text_version, channel, shown_at)
SELECT tenant_id, id, 'time.self_punch', '0123456789abcdef0123456789abcdef', 'WEB', TIMESTAMPTZ '2026-03-06 04:59Z'
FROM employees WHERE tenant_id = :'tenant'::uuid;
INSERT INTO privacy_legal_holds (tenant_id, employee_id, source, reason, placed_by_membership_id)
SELECT e.tenant_id, e.id, 'MANUAL', 'Synthetic case', m.id FROM employees e
JOIN LATERAL (SELECT id FROM user_memberships WHERE tenant_id = e.tenant_id ORDER BY id LIMIT 1) m ON true
WHERE e.tenant_id = :'tenant'::uuid ORDER BY e.id LIMIT 1;
-- T-0242 S3 (0080): every synthetic employee's phone, bound by itself (a synthetic key hash, never a real key).
INSERT INTO time_devices (tenant_id, employee_id, key_hash, platform, status, origin, bound_at, last_seen_on)
SELECT tenant_id, id, sha256(convert_to('synthetic-phone-' || id::text, 'UTF8')), 'ANDROID', 'ACTIVE', 'FIRST_BIND',
       TIMESTAMPTZ '2026-03-06 04:58Z', DATE '2026-03-06'
FROM employees WHERE tenant_id = :'tenant'::uuid;
-- T-0172: a dynamic group (rule sets) and a static one naming every synthetic employee.
INSERT INTO employee_groups (tenant_id, name_ar, name_en, kind, rules)
VALUES (:'tenant'::uuid, 'مجموعة اصطناعية', 'Synthetic group', 'DYNAMIC',
        '{"include": [{"conditions": [{"field": "SERVICE_MONTHS", "min": 3}]}], "exclude": []}'::jsonb),
       (:'tenant'::uuid, 'قائمة اصطناعية', 'Synthetic list', 'STATIC', '{"include": [], "exclude": []}'::jsonb);
INSERT INTO employee_group_people (tenant_id, group_id, employee_id, mode)
SELECT e.tenant_id, g.id, e.id, 'INCLUDE' FROM employees e JOIN employee_groups g ON g.tenant_id = e.tenant_id
WHERE e.tenant_id = :'tenant'::uuid AND g.kind = 'STATIC';
-- T-0240 (migration 0071): an extra manager of the synthetic list.
INSERT INTO employee_group_managers (tenant_id, group_id, employee_id)
SELECT e.tenant_id, g.id, e.id FROM employees e JOIN employee_groups g ON g.tenant_id = e.tenant_id
WHERE e.tenant_id = :'tenant'::uuid AND g.kind = 'STATIC' LIMIT 1;
-- T-0237 slice 2 (migration 0111): the synthetic overtime policy also covers the synthetic list.
INSERT INTO time_policy_targets (tenant_id, policy_id, group_id)
SELECT p.tenant_id, p.id, g.id FROM time_policies p JOIN employee_groups g ON g.tenant_id = p.tenant_id
WHERE p.tenant_id = :'tenant'::uuid AND p.kind = 'OVERTIME' AND g.kind = 'STATIC';
-- T-0121 payroll (migration 0020): a GOSI rate, a component per employee, one run with an entry and payslips.
INSERT INTO payroll_gosi_rates (tenant_id, regime, effective_from, employee_rate_bp, employer_rate_bp, min_wage, max_wage)
VALUES (:'tenant'::uuid, 'SAUDI_LEGACY', DATE '2000-01-01', 975, 1175, 150000, 4500000);
INSERT INTO payroll_pay_components (tenant_id, employee_id, code, name_ar, name_en, amount, effective_from)
SELECT tenant_id, id, 'TRANSPORT', 'بدل نقل', 'Transport allowance', 50000, DATE '2026-01-01'
FROM employees WHERE tenant_id = :'tenant'::uuid;
-- T-0280 S2 (migration 0129): the rows above made their item in payroll_allowances; a ready type that is off.
INSERT INTO payroll_ready_entry_types (tenant_id, kind, code, stopped_at)
VALUES (:'tenant'::uuid, 'DEDUCTION', 'TRAFFIC_FINE', now());
-- T-0282 (migration 0133): the ticket policy and one cost.
INSERT INTO payroll_ticket_policies (tenant_id, pays, includes_family, max_family_members, version)
VALUES (:'tenant'::uuid, 'YEARLY', true, 3, 2);
INSERT INTO payroll_ticket_costs (tenant_id, nationality, amount) VALUES (:'tenant'::uuid, 'EGY', 90000);
-- T-0283 (migration 0136): a trip policy with one city and every employee.
INSERT INTO payroll_trip_cities (tenant_id, name, name_key) VALUES (:'tenant'::uuid, 'مدينة تجريبية', 'مدينه تجريبيه');
INSERT INTO payroll_trip_policies (tenant_id, name, name_key, stay_basis)
VALUES (:'tenant'::uuid, 'Synthetic trips', 'synthetic trips', 'PER_NIGHT');
INSERT INTO payroll_trip_policy_destinations (tenant_id, policy_id, city_id, position, travel_days, accommodation, transport, food)
SELECT p.tenant_id, p.id, c.id, 1, 1, 50000, 20000, 15000
FROM payroll_trip_policies p JOIN payroll_trip_cities c ON c.tenant_id = p.tenant_id WHERE p.tenant_id = :'tenant'::uuid;
INSERT INTO payroll_trip_policy_employees (tenant_id, policy_id, employee_id)
SELECT p.tenant_id, p.id, e.id
FROM payroll_trip_policies p JOIN employees e ON e.tenant_id = p.tenant_id WHERE p.tenant_id = :'tenant'::uuid;
-- T-0270 (migration 0173): a business trip of every employee; the worker approves them at the end of this file.
INSERT INTO payroll_trips (tenant_id, employee_id, city_id, first_day, last_day, purpose, accommodation, transport, food,
                           requested_by_membership_id)
SELECT e.tenant_id, e.id, c.id, DATE '2026-03-10', DATE '2026-03-12', 'Synthetic trip', true, true, false,
       (SELECT id FROM user_memberships WHERE tenant_id = e.tenant_id ORDER BY id LIMIT 1)
FROM employees e JOIN payroll_trip_cities c ON c.tenant_id = e.tenant_id WHERE e.tenant_id = :'tenant'::uuid;
-- T-0297 (migration 0175): the tickets of every employee for a year; the worker approves them at the end of this file.
INSERT INTO payroll_ticket_requests (tenant_id, employee_id, year, family_members, requested_by_membership_id)
SELECT e.tenant_id, e.id, 2026, 0, (SELECT id FROM user_memberships WHERE tenant_id = e.tenant_id ORDER BY id LIMIT 1)
FROM employees e WHERE e.tenant_id = :'tenant'::uuid;
-- T-0285 (migration 0150): an hour policy with every employee.
INSERT INTO payroll_hour_policies (tenant_id, name_ar, name_en, name_ar_key, name_en_key, hours, is_default)
VALUES (:'tenant'::uuid, 'دوام تجريبي', 'Synthetic hours', 'دوام تجريبي', 'synthetic hours', 8, true);
INSERT INTO payroll_hour_policy_employees (tenant_id, policy_id, employee_id)
SELECT p.tenant_id, p.id, e.id
FROM payroll_hour_policies p JOIN employees e ON e.tenant_id = p.tenant_id WHERE p.tenant_id = :'tenant'::uuid;

-- T-0280 S4c (migration 0137): what a legal entity states of the loan policy and of a type of loan.
INSERT INTO loan_entity_policies (tenant_id, legal_entity_id, max_wage_multiple)
SELECT :'tenant'::uuid, id, 3 FROM legal_entities WHERE tenant_id = :'tenant'::uuid LIMIT 1;
INSERT INTO loan_types (tenant_id, kind, name_ar, name_en) VALUES (:'tenant'::uuid, 'LOAN', 'سلفة فرع', 'Branch loan');
INSERT INTO loan_type_entities (tenant_id, loan_type_id, legal_entity_id, stopped)
SELECT :'tenant'::uuid, t.id, l.id, false FROM loan_types t, legal_entities l
WHERE t.tenant_id = :'tenant'::uuid AND l.tenant_id = :'tenant'::uuid LIMIT 1;
-- T-0180 (migration 0041): a remembered entry name.
INSERT INTO payroll_entry_names (tenant_id, kind, name_ar, match_key)
VALUES (:'tenant'::uuid, 'DEDUCTION', 'عجز تجريبي', 'عجز تجريبي');
INSERT INTO payroll_runs (tenant_id, legal_entity_id, period_start, period_end)
SELECT tenant_id, id, DATE '2026-03-01', DATE '2026-03-31' FROM legal_entities WHERE tenant_id = :'tenant'::uuid;
INSERT INTO payroll_run_entries (tenant_id, run_id, employee_id, kind, code, overtime_minutes)
SELECT e.tenant_id, r.id, e.id, 'OVERTIME', 'OVERTIME', 60
FROM employees AS e JOIN payroll_runs AS r ON r.tenant_id = e.tenant_id AND r.legal_entity_id = e.legal_entity_id
WHERE e.tenant_id = :'tenant'::uuid;
INSERT INTO payroll_run_entries (tenant_id, run_id, employee_id, kind, code, amount, payment_way)
SELECT e.tenant_id, r.id, e.id, 'ADDITION', 'BONUS', 1000, 'OUTSIDE_RUN'
FROM employees AS e JOIN payroll_runs AS r ON r.tenant_id = e.tenant_id AND r.legal_entity_id = e.legal_entity_id
WHERE e.tenant_id = :'tenant'::uuid;
-- T-0280 S5 (migration 0147): what the last file of entries of each run did.
INSERT INTO payroll_run_entry_files (tenant_id, run_id, saved_by_membership_id, saved, already_saved, refused, refused_rows)
SELECT r.tenant_id, r.id, (SELECT m.id FROM user_memberships AS m WHERE m.tenant_id = r.tenant_id ORDER BY m.id LIMIT 1), 1, 0, 1,
       '[{"row": 3, "employee_code": "E-SYNTHETIC-9", "problems": [{"field": "employee_code", "code": "NOT_IN_RUN"}]}]'
FROM payroll_runs AS r
WHERE r.tenant_id = :'tenant'::uuid;
-- T-0280 S5 (migration 0141): a note of the payroll team on each of them.
INSERT INTO payroll_run_notes (tenant_id, run_id, employee_id, body, created_by_membership_id)
SELECT r.tenant_id, r.id, e.id, 'Synthetic note', (SELECT m.id FROM user_memberships AS m WHERE m.tenant_id = r.tenant_id ORDER BY m.id LIMIT 1)
FROM employees AS e JOIN payroll_runs AS r ON r.tenant_id = e.tenant_id AND r.legal_entity_id = e.legal_entity_id
WHERE e.tenant_id = :'tenant'::uuid;
-- T-0280 S3m-3 (migration 0148): that amount, recorded as paid by hand.
-- T-0280 S7 (migration 0167): the month somebody joined in, whose run was locked without him.
INSERT INTO payroll_late_joiners (tenant_id, run_id, employee_id, month_start, decided_in_month, joined_on, decision, amount, items, employed_days, attendance, decided_by_membership_id)
SELECT r.tenant_id, r.id, e.id, r.period_start, (r.period_start + interval '1 month')::date, r.period_start + 10, 'PAY', 1000,
       '[{"code": "BASIC", "kind": "EARNING", "name_ar": "الراتب الأساسي", "name_en": "Basic salary", "amount": 1000}]', 21, 'NO_SHEET',
       (SELECT m.id FROM user_memberships AS m WHERE m.tenant_id = r.tenant_id ORDER BY m.id LIMIT 1)
FROM employees AS e JOIN payroll_runs AS r ON r.tenant_id = e.tenant_id AND r.legal_entity_id = e.legal_entity_id
WHERE e.tenant_id = :'tenant'::uuid;
-- T-0294 (migration 0178): a payslip with a late unpaid leave that HR left as it was paid.
INSERT INTO payroll_late_leave_left (tenant_id, run_id, employee_id, days_x100, amount, facts_digest, reason, left_by_membership_id)
SELECT r.tenant_id, r.id, e.id, 100, -1000, repeat('a', 64), 'Synthetic reason',
       (SELECT m.id FROM user_memberships AS m WHERE m.tenant_id = r.tenant_id ORDER BY m.id LIMIT 1)
FROM employees AS e JOIN payroll_runs AS r ON r.tenant_id = e.tenant_id AND r.legal_entity_id = e.legal_entity_id
WHERE e.tenant_id = :'tenant'::uuid;
INSERT INTO payroll_outside_payments (tenant_id, run_id, employee_id, code, amount, paid_on, idempotency_key, recorded_by_membership_id)
SELECT r.tenant_id, r.id, e.id, 'BONUS', 1000, DATE '2026-03-31', gen_random_uuid(), (SELECT m.id FROM user_memberships AS m WHERE m.tenant_id = r.tenant_id ORDER BY m.id LIMIT 1)
FROM employees AS e JOIN payroll_runs AS r ON r.tenant_id = e.tenant_id AND r.legal_entity_id = e.legal_entity_id
WHERE e.tenant_id = :'tenant'::uuid;
INSERT INTO payroll_payslips (tenant_id, run_id, employee_id, employee_code, gosi_regime, days_in_period, employed_days,
                              gross_amount, deduction_amount, net_amount, employer_contribution, lines, facts)
SELECT e.tenant_id, r.id, e.id, e.employee_code, 'SAUDI_LEGACY', 31, 31, 1000000, 97500, 902500, 117500,
       '[{"code": "BASIC", "kind": "EARNING", "amount": 1000000, "quantity": 31, "unit": "DAYS", "rate_bp": null}]',
       '{"absent_days": 0, "late_minutes": 0, "unpaid_leave_days": 0, "overtime_minutes": 60, "attendance_computed_to": null}'
FROM employees AS e JOIN payroll_runs AS r ON r.tenant_id = e.tenant_id AND r.legal_entity_id = e.legal_entity_id
WHERE e.tenant_id = :'tenant'::uuid;
-- T-0203 (migration 0055): a correction of each payslip.
INSERT INTO payroll_payslip_corrections (tenant_id, run_id, employee_id, seq, wrong_lines, right_lines, net_difference, employer_difference, reason, created_by_membership_id)
SELECT p.tenant_id, p.run_id, p.employee_id, 1, p.lines, p.lines, 0, 0, 'Synthetic reason', (SELECT m.id FROM user_memberships AS m WHERE m.tenant_id = p.tenant_id ORDER BY m.id LIMIT 1)
FROM payroll_payslips AS p WHERE p.tenant_id = :'tenant'::uuid;
-- T-0244 S2 (migration 0097): the copy a reopening keeps of each payslip.
INSERT INTO payroll_reopened_payslips (tenant_id, run_id, reopen_count, employee_id, employee_code, gross_amount, deduction_amount,
                                       net_amount, employer_contribution, lines, facts, warnings, locked_at)
SELECT p.tenant_id, p.run_id, 1, p.employee_id, p.employee_code, p.gross_amount, p.deduction_amount, p.net_amount,
       p.employer_contribution, p.lines, p.facts, p.warnings, now()
FROM payroll_payslips AS p WHERE p.tenant_id = :'tenant'::uuid;
-- T-0229 (migration 0060): a court decision and a consent to an attendance difference per employee.
INSERT INTO payroll_court_decisions (tenant_id, employee_id, reference, decided_on, share_bp, created_by_membership_id)
SELECT e.tenant_id, e.id, 'SYN-1', DATE '2026-01-01', 6000, (SELECT m.id FROM user_memberships AS m WHERE m.tenant_id = e.tenant_id ORDER BY m.id LIMIT 1)
FROM employees AS e WHERE e.tenant_id = :'tenant'::uuid;
-- T-0244 S7 (migration 0098): a part of a salary held on a court order per employee, and each payslip left out with it.
INSERT INTO payroll_salary_holds (tenant_id, employee_id, from_month, reason_code, document_reference, share_bp, debt_kind, reason, created_by_membership_id)
SELECT e.tenant_id, e.id, DATE '2026-03-01', 'COURT_ORDER', 'SYN-COURT-1', 2500, 'OTHER', 'Synthetic hold reason', (SELECT m.id FROM user_memberships AS m WHERE m.tenant_id = e.tenant_id ORDER BY m.id LIMIT 1)
FROM employees AS e WHERE e.tenant_id = :'tenant'::uuid;
INSERT INTO payroll_run_exclusions (tenant_id, run_id, employee_id, reason_code, hold_id)
SELECT p.tenant_id, p.run_id, p.employee_id, 'SALARY_HELD', h.id
FROM payroll_payslips AS p JOIN payroll_salary_holds AS h ON h.tenant_id = p.tenant_id AND h.employee_id = p.employee_id
WHERE p.tenant_id = :'tenant'::uuid;
INSERT INTO payroll_difference_consents (tenant_id, employee_id, month, amount, difference_ids, consent_on, created_by_membership_id)
SELECT e.tenant_id, e.id, DATE '2026-01-01', -100, ARRAY[e.id], DATE '2026-02-01', (SELECT m.id FROM user_memberships AS m WHERE m.tenant_id = e.tenant_id ORDER BY m.id LIMIT 1)
FROM employees AS e WHERE e.tenant_id = :'tenant'::uuid;
-- T-0122 loans + end of service (migration 0021): an active loan per employee with 3 installments, the rules,
-- one draft settlement per employee.
INSERT INTO loans (tenant_id, employee_id, kind, principal, installment_count, first_month)
SELECT tenant_id, id, 'LOAN', 300000, 3, DATE '2026-03-01' FROM employees WHERE tenant_id = :'tenant'::uuid;
INSERT INTO loan_installments (tenant_id, loan_id, seq, due_month, amount)
SELECT l.tenant_id, l.id, s.seq, (DATE '2026-03-01' + make_interval(months => s.seq - 1))::date, 100000
FROM loans AS l CROSS JOIN generate_series(1, 3) AS s(seq) WHERE l.tenant_id = :'tenant'::uuid;
-- status is not an INSERT column (grants): activate the way the decision job does.
UPDATE loans SET status = 'ACTIVE', decided_at = now() WHERE tenant_id = :'tenant'::uuid;
-- T-0154 loans lifecycle (migration 0036): a payment record, a change request and a timeline event per loan.
INSERT INTO loan_payments (tenant_id, loan_id, amount, paid_on, method, effect, recorded_by_membership_id)
SELECT l.tenant_id, l.id, 100000, DATE '2026-03-20', 'CASH', 'FEWER_INSTALLMENTS', (SELECT m.id FROM user_memberships AS m WHERE m.tenant_id = l.tenant_id ORDER BY m.id LIMIT 1)
FROM loans AS l WHERE l.tenant_id = :'tenant'::uuid;
INSERT INTO loan_change_requests (tenant_id, loan_id, employee_id, kind, requested_by_membership_id)
SELECT l.tenant_id, l.id, l.employee_id, 'POSTPONE', (SELECT m.id FROM user_memberships AS m WHERE m.tenant_id = l.tenant_id ORDER BY m.id LIMIT 1)
FROM loans AS l WHERE l.tenant_id = :'tenant'::uuid;
INSERT INTO loan_events (tenant_id, loan_id, kind, actor_membership_id)
SELECT l.tenant_id, l.id, 'CHANGE_REQUESTED', (SELECT m.id FROM user_memberships AS m WHERE m.tenant_id = l.tenant_id ORDER BY m.id LIMIT 1)
FROM loans AS l WHERE l.tenant_id = :'tenant'::uuid;
-- T-0279 (migration 0124): a skipped month per loan.
INSERT INTO loan_skipped_months (tenant_id, loan_id, month, amount, counted, skipped_by_membership_id)
SELECT l.tenant_id, l.id, DATE '2026-02-01', 100000, FALSE, (SELECT m.id FROM user_memberships AS m WHERE m.tenant_id = l.tenant_id ORDER BY m.id LIMIT 1)
FROM loans AS l WHERE l.tenant_id = :'tenant'::uuid;
-- T-0279 S3 (migration 0142): a text added to each loan.
INSERT INTO loan_additions (tenant_id, loan_id, field, body, added_by_membership_id)
SELECT l.tenant_id, l.id, 'GUARANTORS', 'Synthetic Guarantor', (SELECT m.id FROM user_memberships AS m WHERE m.tenant_id = l.tenant_id ORDER BY m.id LIMIT 1)
FROM loans AS l WHERE l.tenant_id = :'tenant'::uuid;
-- T-0196 (migration 0047): a correction of the payout record per loan.
INSERT INTO loan_disbursement_corrections (tenant_id, loan_id, seq, paid_on, method, reason, corrected_by_membership_id)
SELECT l.tenant_id, l.id, 1, DATE '2026-03-19', 'CASH', 'Synthetic reason', (SELECT m.id FROM user_memberships AS m WHERE m.tenant_id = l.tenant_id ORDER BY m.id LIMIT 1)
FROM loans AS l WHERE l.tenant_id = :'tenant'::uuid;
-- T-0228 (migration 0061): the employee's answer about each loan.
INSERT INTO loan_consents (tenant_id, loan_id, seq, answer, principal, installment, month, together, monthly_wage, share_bp, limit_bp, loans, answered_by_membership_id)
SELECT l.tenant_id, l.id, 1, 'AGREED', l.principal, 100000, DATE '2026-03-01', 100000, 500000, 2000, 1000, '[]', (SELECT m.id FROM user_memberships AS m WHERE m.tenant_id = l.tenant_id ORDER BY m.id LIMIT 1)
FROM loans AS l WHERE l.tenant_id = :'tenant'::uuid;
INSERT INTO eos_rules (tenant_id, effective_from, rules)
VALUES (:'tenant'::uuid, DATE '2005-01-01', '{"days_per_year": 365, "first_years": 5, "first_rate_bp": 5000}');
-- T-0290 (migration 0160): a correction of that version.
INSERT INTO eos_rule_corrections (tenant_id, rules_id, seq, rules, reason, created_by_membership_id)
SELECT tenant_id, id, 1, rules, 'Synthetic reason', (SELECT m.id FROM user_memberships AS m WHERE m.tenant_id = eos_rules.tenant_id ORDER BY m.id LIMIT 1)
FROM eos_rules WHERE tenant_id = :'tenant'::uuid;
INSERT INTO eos_settlements (tenant_id, employee_id, termination_type, last_working_day, service_days, wage_base,
                             award_amount, leave_encashment, loan_deduction, net_amount, calculation)
SELECT tenant_id, id, 'CONTRACT_END', DATE '2026-12-31', 365, 1250000, 625000, 0, 300000, 325000, '{"lines": []}'
FROM employees WHERE tenant_id = :'tenant'::uuid;
-- T-0290 S-G (migration 0158): what somebody put into each settlement by hand, while it is a draft.
INSERT INTO eos_settlement_entries (tenant_id, settlement_id, kind, code, name_ar, amount, note, idempotency_key, created_by_membership_id)
SELECT s.tenant_id, s.id, 'ADDITION', 'SYNTHETIC', 'إضافة', 100, 'Synthetic', gen_random_uuid(), (SELECT m.id FROM user_memberships AS m WHERE m.tenant_id = s.tenant_id ORDER BY m.id LIMIT 1)
FROM eos_settlements AS s WHERE s.tenant_id = :'tenant'::uuid;
-- T-0290 (migration 0181): the approved request each of them pays.
INSERT INTO eos_settlement_requests (tenant_id, settlement_id, entry_id, request_kind, request_id, first_day, last_day)
SELECT e.tenant_id, e.settlement_id, e.id, 'BUSINESS_TRIP', gen_random_uuid(), DATE '2026-12-01', DATE '2026-12-02'
FROM eos_settlement_entries AS e WHERE e.tenant_id = :'tenant'::uuid;
INSERT INTO eos_settlement_edits (tenant_id, settlement_id, part, calculated, amount, reason, edited_by_membership_id)
SELECT s.tenant_id, s.id, 'AWARD', 100, 90, left('Synthetic reason ' || 'Synthetic', 300), (SELECT m.id FROM user_memberships AS m WHERE m.tenant_id = s.tenant_id ORDER BY m.id LIMIT 1)
FROM eos_settlements AS s WHERE s.tenant_id = :'tenant'::uuid;
INSERT INTO eos_settlement_remarks (tenant_id, settlement_id, body, idempotency_key, created_by_membership_id)
SELECT s.tenant_id, s.id, left('Synthetic', 300), gen_random_uuid(), (SELECT m.id FROM user_memberships AS m WHERE m.tenant_id = s.tenant_id ORDER BY m.id LIMIT 1)
FROM eos_settlements AS s WHERE s.tenant_id = :'tenant'::uuid;
-- T-0290 S-SHEET (migration 0170): a waiting request to review the last days of each leaver.
INSERT INTO eos_settlement_sheets (tenant_id, settlement_id, asked_by_membership_id)
SELECT s.tenant_id, s.id, (SELECT m.id FROM user_memberships AS m WHERE m.tenant_id = s.tenant_id ORDER BY m.id LIMIT 1)
FROM eos_settlements AS s WHERE s.tenant_id = :'tenant'::uuid;
-- T-0152 (migration 0074): an exit case of each employee and its history row.
INSERT INTO exit_cases (tenant_id, employee_id, initiated_by, legal_reason, notice_date, last_working_day,
                        notice_required_days, notice_given_days, internal_reason)
SELECT tenant_id, id, 'NONE', 'FIXED_TERM_END', DATE '2026-12-01', DATE '2026-12-31', 0, 30, 'Synthetic reason'
FROM employees WHERE tenant_id = :'tenant'::uuid;
INSERT INTO exit_case_events (tenant_id, case_id, kind, changes)
SELECT tenant_id, id, 'CREATED', '{"status": {"from": null, "to": "DRAFT"}}'
FROM exit_cases WHERE tenant_id = :'tenant'::uuid;
-- T-0257 (migration 0115): a waiting resignation request of each employee.
INSERT INTO resignation_requests (tenant_id, employee_id, requested_on, last_working_day, reason_code, reason_note,
                                  notice_required_days, notice_given_days, notice_shortfall_days)
SELECT tenant_id, id, DATE '2026-12-01', DATE '2026-12-31', 'OTHER', 'Synthetic note', 30, 30, 0
FROM employees WHERE tenant_id = :'tenant'::uuid;
-- T-0123 letters (migration 0023): one template, one ISSUED salary certificate per employee (status, PDF and hashes
-- are not INSERT columns: issued the way the decision job does; the hash derives from the letter id, globally unique).
INSERT INTO letter_templates (tenant_id, letter_type, language, title, body)
VALUES (:'tenant'::uuid, 'SALARY_CERTIFICATE', 'AR', 'شهادة تعريف بالراتب', 'تشهد {{company.name}} بأن {{employee.name}} يعمل لديها.');
INSERT INTO hr_letters (tenant_id, employee_id, letter_type, language)
SELECT tenant_id, id, 'SALARY_CERTIFICATE', 'AR' FROM employees WHERE tenant_id = :'tenant'::uuid;
UPDATE hr_letters SET status = 'ISSUED', decided_at = now(), issued_at = now(), issued_on = DATE '2026-12-12',
       template_id = (SELECT id FROM letter_templates WHERE tenant_id = :'tenant'::uuid LIMIT 1),
       pdf = '\x255044462d312e370a'::bytea, pdf_sha256 = sha256('\x255044462d312e370a'::bytea),
       verification_hash = sha256(convert_to(id::text, 'UTF8'))
WHERE tenant_id = :'tenant'::uuid;
-- T-0176 S1 (migration 0121): a company letter kind and version 1 of its two wordings.
INSERT INTO letter_kinds (tenant_id, code, origin, name_ar, name_en)
VALUES (:'tenant'::uuid, 'co_training', 'COMPANY', 'خطاب تدريب', 'Training letter');
INSERT INTO letter_template_versions (tenant_id, kind_code, language, version_no, title, body)
VALUES (:'tenant'::uuid, 'co_training', 'AR', 1, 'خطاب تدريب', 'يحضر {{employee.name}} دورة تدريبية.'),
       (:'tenant'::uuid, 'co_training', 'EN', 1, 'Training letter', '{{employee.name}} attends a training course.');
-- T-0176 S2 (migration 0122): the company's letter number series and its counter of the year.
INSERT INTO letter_number_series (tenant_id, prefix, year_basis, padding)
VALUES (:'tenant'::uuid, 'HR', 'GREGORIAN', 4);
INSERT INTO letter_number_counters (tenant_id, series_id, year, next_value)
SELECT tenant_id, id, 2026, 1 FROM letter_number_series WHERE tenant_id = :'tenant'::uuid AND prefix = 'HR';
-- T-0124 custody + discipline (migration 0022): a laptop per employee with its OPEN assignment, one violation
-- type and one approved money penalty per employee. status columns are not INSERT columns (grants): set them the
-- way the services / the decision job do.
INSERT INTO custody_assets (tenant_id, asset_code, category, name, value)
SELECT tenant_id, 'LT-' || employee_code, 'LAPTOP', 'Synthetic laptop', 450000 FROM employees
WHERE tenant_id = :'tenant'::uuid;
INSERT INTO custody_assignments (tenant_id, asset_id, employee_id, assigned_on, condition_out)
SELECT e.tenant_id, a.id, e.id, DATE '2026-02-01', 'GOOD'
FROM employees AS e JOIN custody_assets AS a ON a.tenant_id = e.tenant_id AND a.asset_code = 'LT-' || e.employee_code
WHERE e.tenant_id = :'tenant'::uuid;
UPDATE custody_assets SET status = 'ASSIGNED' WHERE tenant_id = :'tenant'::uuid;
-- T-0154 B3 (migration 0059): a damage case that waits for its decision, per assignment.
INSERT INTO custody_damage_cases (tenant_id, assignment_id, employee_id, cause, description, estimated_cost, opened_by_membership_id)
SELECT s.tenant_id, s.id, s.employee_id, 'DAMAGED', 'Synthetic damage', 10000,
       (SELECT m.id FROM user_memberships AS m WHERE m.tenant_id = s.tenant_id ORDER BY m.id LIMIT 1)
FROM custody_assignments AS s WHERE s.tenant_id = :'tenant'::uuid;
-- T-0154 B2 custody lifecycle (migration 0049): one type, the undertaking and a request for an item per employee.
INSERT INTO custody_types (tenant_id, category, name_ar, name_en)
VALUES (:'tenant'::uuid, 'PHONE', 'هاتف جوال', 'Phone');
INSERT INTO custody_undertakings (tenant_id, version, text_ar, text_en)
VALUES (:'tenant'::uuid, 1, 'أتعهّد بالمحافظة على العهدة وإعادتها عند الطلب.', 'I undertake to look after this item and return it on request.');
INSERT INTO custody_requests (tenant_id, employee_id, kind, type_id, wanted_on, requested_by_membership_id)
SELECT e.tenant_id, e.id, 'ISSUE', t.id, DATE '2027-01-10',
       (SELECT m.id FROM user_memberships AS m WHERE m.tenant_id = e.tenant_id ORDER BY m.id LIMIT 1)
FROM employees AS e JOIN custody_types AS t ON t.tenant_id = e.tenant_id
WHERE e.tenant_id = :'tenant'::uuid;
INSERT INTO discipline_violation_types (tenant_id, code, category, name_ar, name_en, penalties)
VALUES (:'tenant'::uuid, 'late_15_no_impact', 'WORK_HOURS', 'تأخر لغاية 15 دقيقة', 'Late up to 15 minutes',
        '[{"kind": "WRITTEN_WARNING"}, {"kind": "DEDUCTION", "deduction_bp": 500},
          {"kind": "DEDUCTION", "deduction_bp": 1000}, {"kind": "DEDUCTION", "deduction_bp": 2000}]');
INSERT INTO discipline_violations (tenant_id, employee_id, violation_code, occurred_on, discovered_on, prior_count,
                                   occurrence, penalty_kind, deduction_bp, daily_wage, deduction_amount,
                                   investigation_notes)
SELECT tenant_id, id, 'late_15_no_impact', DATE '2026-03-02', DATE '2026-03-02', 1, 2, 'DEDUCTION', 500, 33333, 1667,
       'Synthetic investigation'
FROM employees WHERE tenant_id = :'tenant'::uuid;
UPDATE discipline_violations SET status = 'APPROVED', decided_at = now(), deduct_month = DATE '2026-03-01'
WHERE tenant_id = :'tenant'::uuid;
-- T-0142 (migration 0030): the employee's statement on each violation and an open objection to it.
INSERT INTO discipline_violation_responses (tenant_id, violation_id, employee_id, statement, statement_at)
SELECT tenant_id, id, employee_id, 'Synthetic statement', now()
FROM discipline_violations WHERE tenant_id = :'tenant'::uuid;
INSERT INTO discipline_objections (tenant_id, violation_id, employee_id, filed_by_membership_id, text,
                                   objection_deadline, answer_due_on)
SELECT v.tenant_id, v.id, v.employee_id,
       (SELECT m.id FROM user_memberships AS m WHERE m.tenant_id = v.tenant_id ORDER BY m.id LIMIT 1),
       'Synthetic objection', DATE '2026-04-30', DATE '2026-05-15'
FROM discipline_violations AS v WHERE v.tenant_id = :'tenant'::uuid;
-- T-0299 (migration 0185): a category with its names.
INSERT INTO discipline_categories (tenant_id, code, name_ar, name_en)
VALUES (:'tenant'::uuid, 'WORK_HOURS', 'مواعيد العمل', 'Working hours');
-- T-0327 (migration 0191): a severity with its names.
INSERT INTO discipline_severities (tenant_id, code, name_ar, name_en, position)
VALUES (:'tenant'::uuid, 'HIGH', 'عالية', 'High', 30);
-- T-0299 (migration 0182): an exemption from each violation and a report about each employee; the counters fill themselves.
INSERT INTO discipline_exemptions (tenant_id, violation_id, employee_id, reason, exempted_by_membership_id,
                                   given_up_amount, taken_amount)
SELECT v.tenant_id, v.id, v.employee_id, 'Synthetic exemption',
       (SELECT m.id FROM user_memberships AS m WHERE m.tenant_id = v.tenant_id ORDER BY m.id LIMIT 1), 0, 0
FROM discipline_violations AS v WHERE v.tenant_id = :'tenant'::uuid;
INSERT INTO discipline_reports (tenant_id, employee_id, violation_code, occurred_on, reported_on, description,
                                reported_by_membership_id)
SELECT e.tenant_id, e.id, 'late_15_no_impact', DATE '2026-03-03', DATE '2026-03-03', 'Synthetic report',
       (SELECT m.id FROM user_memberships AS m WHERE m.tenant_id = e.tenant_id ORDER BY m.id LIMIT 1)
FROM employees AS e WHERE e.tenant_id = :'tenant'::uuid;
-- T-0119 today (migration 0018): one alert per identity document and a read receipt of each.
INSERT INTO today_alerts (tenant_id, kind, threshold_days, employee_id, subject_id, detail_code, due_date)
SELECT tenant_id, 'DOCUMENT_EXPIRING', 90, employee_id, id, document_type, coalesce(expiry_date, DATE '2027-01-01')
FROM identity_documents WHERE tenant_id = :'tenant'::uuid;
INSERT INTO today_alert_receipts (tenant_id, alert_id, membership_id, read_at)
SELECT a.tenant_id, a.id, m.id, now()
FROM today_alerts AS a JOIN user_memberships AS m ON m.tenant_id = a.tenant_id WHERE a.tenant_id = :'tenant'::uuid;
-- T-0130 notifications (migration 0028): a DOCUMENT_EXPIRING notification per document for every member.
INSERT INTO notifications (tenant_id, recipient_membership_id, kind, entity_type, entity_id, employee_id, params,
                           dedupe_key)
SELECT d.tenant_id, m.id, 'DOCUMENT_EXPIRING', 'IDENTITY_DOCUMENT', d.id, d.employee_id,
       jsonb_build_object('document_type', d.document_type, 'threshold_days', 60),
       'DOCUMENT_EXPIRING:' || replace(d.id::text, '-', '') || ':drill'
FROM identity_documents AS d JOIN user_memberships AS m ON m.tenant_id = d.tenant_id
WHERE d.tenant_id = :'tenant'::uuid;
-- T-0173 e-mail (migration 0092): every member's preferences and the company's sending server (no password:
-- the secret stays unset, `password_set` false).
INSERT INTO email_preferences (tenant_id, membership_id, language, mode)
SELECT tenant_id, id, 'AR', 'DAILY' FROM user_memberships WHERE tenant_id = :'tenant'::uuid;
INSERT INTO email_transports (tenant_id, host, port, security, username, from_address, from_name_ar, from_name_en)
VALUES (:'tenant'::uuid, 'smtp.example.test', 587, 'STARTTLS', 'synthetic', 'hr@example.test', 'الموارد البشرية',
        'Synthetic HR');
-- T-0173 S2 (migration 0095): one mail per notice of the tenant (each with its item), and one refused address of a
-- member (a hash of a synthetic value, never an address).
INSERT INTO email_outbox (tenant_id, membership_id, purpose, kind_counts, notification_id)
SELECT n.tenant_id, n.recipient_membership_id, 'NOTICE', jsonb_build_object(n.kind, 1), n.id
FROM notifications AS n WHERE n.tenant_id = :'tenant'::uuid;
INSERT INTO email_outbox_items (tenant_id, outbox_id, notification_id)
SELECT o.tenant_id, o.id, o.notification_id FROM email_outbox AS o
WHERE o.tenant_id = :'tenant'::uuid AND o.notification_id IS NOT NULL;
INSERT INTO email_suppressions (tenant_id, membership_id, reason, address_sha256)
SELECT tenant_id, id, 'PERMANENT_REFUSAL', sha256(convert_to('drill-' || id::text, 'UTF8'))
FROM user_memberships WHERE tenant_id = :'tenant'::uuid;
-- T-0148 tasks (migration 0035): a template, a rule, a series with its first task, the counter, and the task's
-- checklist item, comment and timeline event.
INSERT INTO task_templates (tenant_id, name_ar, name_en, title_pattern)
VALUES (:'tenant'::uuid, 'قالب تجريبي', 'Synthetic template', 'Synthetic task');
INSERT INTO task_rules (tenant_id, event_code, name_ar, name_en, lines, enabled)
VALUES (:'tenant'::uuid, 'REQUEST_APPROVED', 'قاعدة تجريبية', 'Synthetic rule', '[{"title": "Synthetic task"}]', false);
INSERT INTO task_series (tenant_id, creator_membership_id, frequency, next_due_on, lead_days)
SELECT tenant_id, id, 'DAILY', DATE '2026-12-31', 3
FROM user_memberships WHERE tenant_id = :'tenant'::uuid ORDER BY id LIMIT 1;
INSERT INTO task_counters (tenant_id, year, last_value) VALUES (:'tenant'::uuid, 2026, 1);
INSERT INTO tasks (tenant_id, number, title, source, creator_membership_id, assignee_membership_id, proof_mode,
                   series_id, due_on)
SELECT s.tenant_id, 'TSK-2026-000001', 'Synthetic task', 'MANUAL', s.creator_membership_id, s.creator_membership_id,
       'SELF', s.id, DATE '2026-12-30'
FROM task_series AS s WHERE s.tenant_id = :'tenant'::uuid;
INSERT INTO task_checklist_items (tenant_id, task_id, position, text)
SELECT tenant_id, id, 0, 'Synthetic item' FROM tasks WHERE tenant_id = :'tenant'::uuid;
INSERT INTO task_comments (tenant_id, task_id, author_membership_id, body)
SELECT tenant_id, id, creator_membership_id, 'Synthetic comment' FROM tasks WHERE tenant_id = :'tenant'::uuid;
INSERT INTO task_events (tenant_id, task_id, kind, actor_membership_id)
SELECT tenant_id, id, 'CREATED', creator_membership_id FROM tasks WHERE tenant_id = :'tenant'::uuid;
-- T-0199 (migration 0045): a run of the rule and the step that opened the task.
INSERT INTO task_rule_runs (tenant_id, rule_id, event_code, source_ref, outcome, plan)
SELECT tenant_id, id, 'REQUEST_APPROVED', gen_random_uuid(), 'MATCHED', '{"lines": []}'
FROM task_rules WHERE tenant_id = :'tenant'::uuid;
INSERT INTO task_rule_steps (tenant_id, run_id, line, outcome, task_id)
SELECT r.tenant_id, r.id, 0, 'OPENED', t.id
FROM task_rule_runs AS r JOIN tasks AS t ON t.tenant_id = r.tenant_id
WHERE r.tenant_id = :'tenant'::uuid;
-- T-0258 S1 (migration 0113): an exit plan on the synthetic rule (a draft for everyone).
INSERT INTO exit_plans (tenant_id, rule_id)
SELECT tenant_id, id FROM task_rules WHERE tenant_id = :'tenant'::uuid;
-- T-0209 (migration 0179): a task of the company, and the rule of the approval path that opens it.
INSERT INTO company_tasks (tenant_id, module, name_ar, name_en, due_days, assignee_kind, assignee_membership_id)
SELECT tenant_id, 'GENERAL', 'مهمة تجريبية', 'Synthetic company task', 3, 'PERSON', id
FROM user_memberships WHERE tenant_id = :'tenant'::uuid ORDER BY id LIMIT 1;
INSERT INTO task_rules (tenant_id, event_code, name_ar, name_en, lines, chain_id)
SELECT tenant_id, 'REQUEST_CHAIN_APPROVED', 'مهام تجريبية', 'Synthetic path tasks', '[]', id
FROM approval_chains WHERE tenant_id = :'tenant'::uuid AND bound_to IS NULL ORDER BY id LIMIT 1;
INSERT INTO approval_chain_tasks (tenant_id, rule_id, company_task_id, position)
SELECT r.tenant_id, r.id, c.id, 0
FROM task_rules AS r JOIN company_tasks AS c ON c.tenant_id = r.tenant_id
WHERE r.tenant_id = :'tenant'::uuid AND r.chain_id IS NOT NULL;
-- T-0111 files (migration 0040): metadata only; the encrypted bytes live in object storage, outside this drill.
INSERT INTO files (tenant_id, owner_type, owner_id, file_name, content_type, size_bytes, sha256, uploaded_by_membership_id)
SELECT tenant_id, 'synthetic_record', gen_random_uuid(), 'synthetic.pdf', 'application/pdf', 10,
       sha256('synthetic'::bytea), id
FROM user_memberships WHERE tenant_id = :'tenant'::uuid ORDER BY id LIMIT 1;
INSERT INTO file_links (tenant_id, file_id, membership_id, token_hash, expires_at)
SELECT tenant_id, id, uploaded_by_membership_id, sha256(convert_to(id::text, 'UTF8')), now() + interval '1 minute'
FROM files WHERE tenant_id = :'tenant'::uuid;
-- T-0244 S4 follow-ups (migration 0107): that file as one employee's payslip PDF made by a queued operation.
INSERT INTO payroll_payslip_files (tenant_id, operation_id, run_id, employee_id, employee_code, file_id, owner_ref,
                                   run_calculated_at, made_while_locked)
SELECT f.tenant_id, o.id, r.id, e.id, e.employee_code, f.id, f.owner_id, now(), false
FROM files AS f
JOIN async_operations AS o ON o.tenant_id = f.tenant_id
JOIN employees AS e ON e.tenant_id = f.tenant_id
JOIN payroll_runs AS r ON r.tenant_id = f.tenant_id
WHERE f.tenant_id = :'tenant'::uuid
ORDER BY o.id, e.id, r.id
LIMIT 1;
-- T-0149 attendance month (migration 0039): the March sheet with decisions, opinions and an exclusion, confirmed as
-- version 1 with a day per employee; then a late fact per employee and the confirmation in the history.
INSERT INTO time_sheets (tenant_id, legal_entity_id, month)
SELECT tenant_id, id, DATE '2026-03-01' FROM legal_entities WHERE tenant_id = :'tenant'::uuid ORDER BY id LIMIT 1;
INSERT INTO time_sheet_decisions (tenant_id, sheet_id, employee_id, work_date, item, decision, facts, reason,
                                  decided_by_membership_id)
SELECT s.tenant_id, s.id, e.id, DATE '2026-03-05', 'ABSENCE', 'EXCUSED', '{}', 'Synthetic reason',
       (SELECT m.id FROM user_memberships AS m WHERE m.tenant_id = s.tenant_id ORDER BY m.id LIMIT 1)
FROM time_sheets AS s JOIN employees AS e ON e.tenant_id = s.tenant_id WHERE s.tenant_id = :'tenant'::uuid;
INSERT INTO time_sheet_opinions (tenant_id, sheet_id, employee_id, work_date, item, opinion, note,
                                 given_by_membership_id)
SELECT d.tenant_id, d.sheet_id, d.employee_id, d.work_date, 'ABSENCE',
       'WORKED_OR_EXCUSED', 'Synthetic note', d.decided_by_membership_id
FROM time_sheet_decisions AS d WHERE d.tenant_id = :'tenant'::uuid;
INSERT INTO time_sheet_exclusions (tenant_id, sheet_id, employee_id, reason, excluded_by_membership_id)
SELECT tenant_id, sheet_id, employee_id, 'Synthetic reason', decided_by_membership_id
FROM time_sheet_decisions WHERE tenant_id = :'tenant'::uuid ORDER BY employee_id LIMIT 1;
-- T-0256 S1 (migration 0084): the first week of March marked ready for payroll while the sheet is open.
INSERT INTO time_sheet_ready_days (tenant_id, sheet_id, work_date, marked_by_membership_id)
SELECT s.tenant_id, s.id, day::date,
       (SELECT m.id FROM user_memberships AS m WHERE m.tenant_id = s.tenant_id ORDER BY m.id LIMIT 1)
FROM time_sheets AS s, generate_series(DATE '2026-03-01', DATE '2026-03-07', interval '1 day') AS day
WHERE s.tenant_id = :'tenant'::uuid;
INSERT INTO time_sheet_versions (tenant_id, sheet_id, version_no, closed_through, policy, confirmed_by_membership_id)
SELECT s.tenant_id, s.id, 1, DATE '2026-03-31', '{"time.sheet_close_day": "MONTH_END"}',
       (SELECT m.id FROM user_memberships AS m WHERE m.tenant_id = s.tenant_id ORDER BY m.id LIMIT 1)
FROM time_sheets AS s WHERE s.tenant_id = :'tenant'::uuid;
INSERT INTO time_sheet_days (tenant_id, version_id, employee_id, work_date, status, absence_excused)
SELECT v.tenant_id, v.id, e.id, DATE '2026-03-05', 'ABSENT', true
FROM time_sheet_versions AS v JOIN employees AS e ON e.tenant_id = v.tenant_id WHERE v.tenant_id = :'tenant'::uuid;
-- T-0288 S2 (migration 0163): where a person stands on the confirmed sheet.
INSERT INTO time_sheet_people (tenant_id, version_id, employee_id, first_day, last_day)
SELECT v.tenant_id, v.id, e.id, DATE '2026-03-02', DATE '2026-03-31'
FROM time_sheet_versions AS v JOIN employees AS e ON e.tenant_id = v.tenant_id WHERE v.tenant_id = :'tenant'::uuid;
UPDATE time_sheets SET current_version_id = (SELECT v.id FROM time_sheet_versions AS v WHERE v.sheet_id = time_sheets.id)
WHERE tenant_id = :'tenant'::uuid;
-- T-0288 S2d (migration 0172): and his run was sent before it was confirmed.
INSERT INTO time_sheet_unpaid_people (tenant_id, version_id, employee_id)
SELECT v.tenant_id, v.id, e.id
FROM time_sheet_versions AS v JOIN employees AS e ON e.tenant_id = v.tenant_id WHERE v.tenant_id = :'tenant'::uuid;
INSERT INTO time_sheet_differences (tenant_id, version_id, employee_id, work_date, cause, day_before, day_after)
SELECT tenant_id, version_id, employee_id, work_date, 'PUNCH', '{"status": "ABSENT"}', '{"status": "PRESENT"}'
FROM time_sheet_days WHERE tenant_id = :'tenant'::uuid;
-- T-0290 (migration 0174): the draft settlement of each of these people takes the changed day.
INSERT INTO payroll_settlement_differences (tenant_id, settlement_id, difference_id, employee_id, choice, facts_digest, chosen_by_membership_id, claimed_at)
SELECT d.tenant_id, s.id, d.id, d.employee_id, 'TAKE', repeat('0', 64), (SELECT m.id FROM user_memberships AS m WHERE m.tenant_id = d.tenant_id ORDER BY m.id LIMIT 1), now()
FROM time_sheet_differences AS d JOIN eos_settlements AS s ON s.tenant_id = d.tenant_id AND s.employee_id = d.employee_id
WHERE d.tenant_id = :'tenant'::uuid;
-- T-0290 (migration 0176): each of them pays the last day of its person.
INSERT INTO payroll_settled_days (tenant_id, settlement_id, employee_id, work_date)
SELECT tenant_id, id, employee_id, last_working_day FROM eos_settlements WHERE tenant_id = :'tenant'::uuid;
-- T-0152 S2 (migration 0118): each settlement confirmed (the way the approval decision moves it) and its one payment.
UPDATE eos_settlements SET status = 'PENDING_APPROVAL' WHERE tenant_id = :'tenant'::uuid;
UPDATE eos_settlements SET status = 'CONFIRMED', confirmed_at = now() WHERE tenant_id = :'tenant'::uuid;
INSERT INTO eos_settlement_payments (tenant_id, settlement_id, amount, paid_on, method, reference, recorded_by_membership_id)
SELECT s.tenant_id, s.id, s.net_amount, DATE '2027-01-05', 'BANK_TRANSFER', 'SYNTHETIC-TRX-1', (SELECT m.id FROM user_memberships AS m WHERE m.tenant_id = s.tenant_id ORDER BY m.id LIMIT 1)
FROM eos_settlements AS s WHERE s.tenant_id = :'tenant'::uuid;
-- T-0152 (migration 0123): that payment reversed, as a wrong record is.
INSERT INTO eos_settlement_payment_reversals (tenant_id, settlement_id, payment_id, reason, idempotency_key, reversed_by_membership_id)
SELECT tenant_id, settlement_id, id, 'Synthetic reason', gen_random_uuid(), recorded_by_membership_id
FROM eos_settlement_payments WHERE tenant_id = :'tenant'::uuid;
INSERT INTO time_sheet_events (tenant_id, sheet_id, kind, version_id, actor_membership_id)
SELECT tenant_id, sheet_id, 'CONFIRMED', id, confirmed_by_membership_id
FROM time_sheet_versions WHERE tenant_id = :'tenant'::uuid;
-- T-0250 S1 (migration 0110): the runs above took the default pay group of their legal entity; a second group with
-- one employee placed in it from 2030-01 (no run covers that month).
INSERT INTO payroll_pay_groups (tenant_id, legal_entity_id, name_ar, name_en)
SELECT tenant_id, id, 'مجموعة الفرع', 'Branch group' FROM legal_entities WHERE tenant_id = :'tenant'::uuid;
INSERT INTO payroll_pay_group_members (tenant_id, employee_id, legal_entity_id, pay_group_id, from_month)
SELECT e.tenant_id, e.id, g.legal_entity_id, g.id, DATE '2030-01-01'
FROM employees AS e JOIN payroll_pay_groups AS g ON g.tenant_id = e.tenant_id AND g.legal_entity_id = e.legal_entity_id
WHERE e.tenant_id = :'tenant'::uuid AND NOT g.is_default;
-- T-0288 (migration 0154): that group has a cut-off day, and one month of it ends earlier.
UPDATE payroll_pay_groups SET attendance_source = 'LIVE', cutoff_day = 25
WHERE tenant_id = :'tenant'::uuid AND NOT is_default;
INSERT INTO payroll_pay_group_windows (tenant_id, pay_group_id, month, ends_on)
SELECT tenant_id, id, DATE '2030-01-01', DATE '2030-01-20' FROM payroll_pay_groups WHERE tenant_id = :'tenant'::uuid AND NOT is_default;
-- T-0250 S3 (migration 0127): a payroll manager of that group.
INSERT INTO payroll_pay_group_managers (tenant_id, pay_group_id, membership_id, role, created_by_membership_id)
SELECT g.tenant_id, g.id, m.id, 'RUN_VIEWER', m.id
FROM payroll_pay_groups AS g
CROSS JOIN LATERAL (SELECT u.id FROM user_memberships AS u WHERE u.tenant_id = g.tenant_id ORDER BY u.id LIMIT 1) AS m
WHERE g.tenant_id = :'tenant'::uuid AND NOT g.is_default;
-- T-0290 S-C (migration 0156): what the company states about settlements, and that group about leave pay.
INSERT INTO eos_settlement_settings (tenant_id, final_needs_sheet, advance_min_days, updated_by_membership_id)
SELECT tenant_id, true, 5, id FROM user_memberships WHERE tenant_id = :'tenant'::uuid ORDER BY id LIMIT 1;
INSERT INTO eos_group_leave_pay (tenant_id, pay_group_id, basis, allowance_codes, updated_by_membership_id)
SELECT g.tenant_id, g.id, 'BASIC_PLUS', '{HOUSING}', m.id
FROM payroll_pay_groups AS g
CROSS JOIN LATERAL (SELECT u.id FROM user_memberships AS u WHERE u.tenant_id = g.tenant_id ORDER BY u.id LIMIT 1) AS m
WHERE g.tenant_id = :'tenant'::uuid AND NOT g.is_default;
-- T-0290 S-B (migration 0166): that group states a formula for its leave balance and takes it back.
INSERT INTO eos_settlement_formulas (tenant_id, pay_group_id, formula, effective_from, seq, parts, created_by_membership_id)
SELECT g.tenant_id, g.id, 'LEAVE_BALANCE', v.effective_from, v.seq, v.parts, m.id
FROM payroll_pay_groups AS g
CROSS JOIN LATERAL (SELECT u.id FROM user_memberships AS u WHERE u.tenant_id = g.tenant_id ORDER BY u.id LIMIT 1) AS m
CROSS JOIN (VALUES
    (DATE '2026-01-01', 1, '[{"type": "VARIABLE", "key": "LEAVE_WAGE"}]'::jsonb),
    (DATE '2026-06-01', 2, NULL)
) AS v (effective_from, seq, parts)
WHERE g.tenant_id = :'tenant'::uuid AND NOT g.is_default;
-- T-0251 S1 (migrations 0114, 0126, 0149, 0151): the company states its payroll day basis (the built-in value) and lines of their own
-- for the days before joining and for annual leave, and the second pay group its proration. The runs below take them when they are inserted.
INSERT INTO payroll_calculation_settings (tenant_id, day_basis, joiner_difference, paid_leave_difference, salary_change_in_month)
VALUES (:'tenant'::uuid, 'DAYS_30', 'OWN_LINES', 'OWN_LINES', 'FROM_ITS_DAY');
INSERT INTO payroll_calculation_settings (tenant_id, pay_group_id, proration)
SELECT tenant_id, id, 'CALENDAR_DAYS' FROM payroll_pay_groups WHERE tenant_id = :'tenant'::uuid AND NOT is_default;
-- T-0280 S3a (migration 0131): a formula of the company for an allowance nobody here has, and the fixed amount for the second
-- pay group.
INSERT INTO payroll_item_settings (tenant_id, item_kind, item_code, calculation, formula)
VALUES (:'tenant'::uuid, 'ALLOWANCE', 'COMMISSION_ALLOWANCE', 'FORMULA', '[{"type": "VARIABLE", "key": "FIXED_AMOUNT"}]'::jsonb);
INSERT INTO payroll_item_settings (tenant_id, pay_group_id, item_kind, item_code, calculation)
SELECT tenant_id, id, 'ALLOWANCE', 'COMMISSION_ALLOWANCE', 'FIXED_AMOUNT' FROM payroll_pay_groups
WHERE tenant_id = :'tenant'::uuid AND NOT is_default;
-- T-0280 S3f (migration 0138): an addition with both ways; an entry of it outside the run stands above.
INSERT INTO payroll_item_settings (tenant_id, item_kind, item_code, payment_way, default_way)
VALUES (:'tenant'::uuid, 'ADDITION', 'BONUS', 'BOTH', 'OUTSIDE_RUN');
-- T-0150 (migration 0056): a locked month; every payment is recorded, then the first one is undone.
INSERT INTO payroll_runs (tenant_id, legal_entity_id, period_start, period_end)
SELECT tenant_id, id, DATE '2026-01-01', DATE '2026-01-31' FROM legal_entities WHERE tenant_id = :'tenant'::uuid;
INSERT INTO payroll_payslips (tenant_id, run_id, employee_id, employee_code, days_in_period, employed_days, gross_amount,
                              deduction_amount, net_amount, employer_contribution, lines, facts)
SELECT e.tenant_id, r.id, e.id, e.employee_code, 31, 31, 500000, 0, 500000, 0, '[]',
       '{"absent_days": 0, "late_minutes": 0, "unpaid_leave_days": 0, "overtime_minutes": 0, "attendance_computed_to": null}'
FROM employees AS e JOIN payroll_runs AS r ON r.tenant_id = e.tenant_id AND r.legal_entity_id = e.legal_entity_id
WHERE e.tenant_id = :'tenant'::uuid AND r.period_start = DATE '2026-01-01';
UPDATE payroll_runs SET status = 'CALCULATED', calculated_at = now() WHERE tenant_id = :'tenant'::uuid AND period_start = DATE '2026-01-01';
UPDATE payroll_runs SET status = 'REVIEWED', reviewed_at = now() WHERE tenant_id = :'tenant'::uuid AND period_start = DATE '2026-01-01';
UPDATE payroll_runs SET status = 'APPROVED', approved_at = now() WHERE tenant_id = :'tenant'::uuid AND period_start = DATE '2026-01-01';
UPDATE payroll_runs SET status = 'LOCKED', locked_at = now() WHERE tenant_id = :'tenant'::uuid AND period_start = DATE '2026-01-01';
INSERT INTO payroll_salary_places (tenant_id, run_id, employee_id, amount, state, paid_on, method, reference)
SELECT p.tenant_id, p.run_id, p.employee_id, p.net_amount, 'HANDED_OVER', DATE '2026-01-28', 'BANK_TRANSFER', 'TRX-1'
FROM payroll_payslips AS p JOIN payroll_runs AS r ON r.tenant_id = p.tenant_id AND r.id = p.run_id
WHERE p.tenant_id = :'tenant'::uuid AND r.payments_tracked;
INSERT INTO payroll_payment_events (tenant_id, place_id, run_id, employee_id, seq, kind, by_membership_id)
SELECT s.tenant_id, s.id, s.run_id, s.employee_id, 1, 'RECORDED',
       (SELECT m.id FROM user_memberships AS m WHERE m.tenant_id = s.tenant_id ORDER BY m.id LIMIT 1)
FROM payroll_salary_places AS s WHERE s.tenant_id = :'tenant'::uuid;
INSERT INTO payroll_payment_events (tenant_id, place_id, run_id, employee_id, seq, kind, reason, by_membership_id)
SELECT tenant_id, place_id, run_id, employee_id, 2, 'UNDONE', 'Synthetic reason', by_membership_id
FROM payroll_payment_events WHERE tenant_id = :'tenant'::uuid ORDER BY place_id LIMIT 1;
UPDATE payroll_salary_places SET closed_at = now(), closed_as = 'UNDONE'
WHERE tenant_id = :'tenant'::uuid AND id IN (SELECT place_id FROM payroll_payment_events WHERE kind = 'UNDONE');
-- T-0261 (migration 0177): the payment that was undone is in a prepared transfer now.
WITH s AS (SELECT p.tenant_id, p.run_id, p.employee_id, p.id, p.net_amount
           FROM payroll_salary_places AS c JOIN payroll_payslips AS p ON p.tenant_id = c.tenant_id AND p.run_id = c.run_id AND p.employee_id = c.employee_id
           WHERE c.tenant_id = :'tenant'::uuid AND c.closed_as = 'UNDONE' ORDER BY p.id LIMIT 1),
     t AS (INSERT INTO payroll_transfers (tenant_id, number, run_id, way, state, recorded_singly, created_by_membership_id)
           SELECT s.tenant_id, 1, s.run_id, 'DIRECT', 'PREPARED', true,
                  (SELECT m.id FROM user_memberships AS m WHERE m.tenant_id = s.tenant_id ORDER BY m.id LIMIT 1)
           FROM s RETURNING tenant_id, id)
INSERT INTO payroll_transfer_people (tenant_id, transfer_id, run_id, employee_id, payslip_id, amount)
SELECT t.tenant_id, t.id, s.run_id, s.employee_id, s.id, s.net_amount FROM t, s;
-- T-0244 S5 safeguards (migration 0105): items a skip gave back, one per employee on the January run; the first is
-- closed as settled outside. Fixed skip time and synthetic item ids (deterministic fingerprint).
INSERT INTO payroll_skip_items (tenant_id, run_id, skipped_at, kind, item_id, employee_id, amount, deducted_before)
SELECT p.tenant_id, p.run_id, TIMESTAMPTZ '2026-02-01 00:00:00+00', 'PENALTY', md5(p.employee_id::text)::uuid,
       p.employee_id, 10000, 0
FROM payroll_payslips AS p JOIN payroll_runs AS r ON r.tenant_id = p.tenant_id AND r.id = p.run_id
WHERE p.tenant_id = :'tenant'::uuid AND r.period_start = DATE '2026-01-01';
UPDATE payroll_skip_items SET outcome = 'SETTLED_OUTSIDE', outcome_reason = 'Synthetic reason',
       decided_at = TIMESTAMPTZ '2026-02-02 00:00:00+00',
       decided_by_membership_id = (SELECT m.id FROM user_memberships AS m WHERE m.tenant_id = payroll_skip_items.tenant_id
                                   ORDER BY m.id LIMIT 1)
WHERE tenant_id = :'tenant'::uuid
  AND id = (SELECT id FROM payroll_skip_items WHERE tenant_id = :'tenant'::uuid ORDER BY employee_id LIMIT 1);
-- T-0265 S1b: the first employee muted the "shift starts soon" punch reminder.
INSERT INTO time_punch_reminder_mutes (tenant_id, employee_id, before_start)
SELECT e.tenant_id, e.id, true FROM employees e WHERE e.tenant_id = :'tenant'::uuid ORDER BY e.id LIMIT 1;
COMMIT;
-- T-0270: only the worker writes the decision and the amount of a trip, and its days of attendance.
\connect datropix app_worker
BEGIN;
SELECT set_config('app.tenant_id', :'tenant', true) AS tenant \gset
UPDATE payroll_trips SET status = 'APPROVED', decided_at = now(), terms = '{"synthetic": true}'::jsonb, amount = 70000
WHERE tenant_id = :'tenant'::uuid;
INSERT INTO time_trip_days (tenant_id, employee_id, trip_id, first_day, last_day)
SELECT tenant_id, employee_id, id, first_day, last_day FROM payroll_trips WHERE tenant_id = :'tenant'::uuid;
-- T-0297: the same of a ticket request.
UPDATE payroll_ticket_requests SET status = 'APPROVED', decided_at = now(), terms = '{"synthetic": true}'::jsonb, amount = 90000
WHERE tenant_id = :'tenant'::uuid;
COMMIT;
\connect datropix app_user
