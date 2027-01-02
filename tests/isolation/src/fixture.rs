//! The shared fixture (T-0041 "Test fixture"): tenants A and B with every default role, a user who
//! is a member of both, tenant C with no rows at all, and at least one row of EVERY registered tenant
//! table in A and in B. Every free-text value of a tenant carries its marker (`zz-tenant-b-<hex>`), so
//! "B leaked" is a substring search. Written as the table owner (`app_migrator`): FORCE RLS applies to
//! it too, so every tenant row is written in a transaction that sets `app.tenant_id` first.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU32, Ordering};

use db::testing::TestDb;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::probe;
use crate::registry::{FIXTURE_PERMISSION, TENANT_TABLES, TenantTable};

/// The default roles of platform-core §2 (seeded per tenant; T-0094 will seed them for real).
pub const DEFAULT_ROLES: [&str; 5] = ["owner", "hr_admin", "hr_officer", "manager", "employee"];

#[derive(Debug, Clone)]
pub struct Tenant {
    pub id: Uuid,
    /// Present in every free-text value of this tenant.
    pub marker: String,
    /// Lower-case identifier prefix for keys and codes of this tenant (`zzb1a2b3c4d`).
    pub tag: String,
    pub owner_user: Uuid,
    pub owner_membership: Uuid,
    /// A membership with no role assignment (FK probes assign roles to it).
    pub bare_membership: Uuid,
    pub role_ids: BTreeMap<&'static str, Uuid>,
    /// A role code that exists in this tenant only.
    pub only_role_code: String,
    pub legal_entity: Uuid,
    /// A job of this tenant (max_attempts = 1), the target of the job FK probes (T-0110).
    pub job: Uuid,
    /// An approval request type of this tenant (T-0113 FK probes).
    pub approval_request_type: Uuid,
    /// An approval request of this tenant, by the owner (T-0113 FK probes).
    pub approval_request: Uuid,
    /// T-0117: an org unit, a position and an employee of this tenant (people FK probes).
    pub org_unit: Uuid,
    pub position: Uuid,
    pub employee: Uuid,
    /// T-0118: a leave type (version) of this tenant (leave FK probes).
    pub leave_type: Uuid,
    /// T-0221 / T-0116 (0085): the approved leave request of this tenant (year-end correction FK probe).
    pub leave_request: Uuid,
    /// T-0120: a shift of this tenant (attendance FK probes).
    pub shift: Uuid,
    /// T-0121: a DRAFT payroll run of this tenant (payroll FK probes).
    pub payroll_run: Uuid,
    /// T-0122: a PENDING loan of this tenant (installment FK probe).
    pub loan: Uuid,
    /// T-0123: a letter template of this tenant (letter template FK probe).
    pub letter_template: Uuid,
    /// T-0176: the code of a company letter kind of this tenant (kind FK probe).
    pub letter_kind_code: String,
    /// T-0176 S2: a wording version of that kind and a letter number series of this tenant.
    pub letter_template_version: Uuid,
    pub letter_number_series: Uuid,
    /// T-0119: a Today-board alert of this tenant (receipt FK probe).
    pub today_alert: Uuid,
    /// T-0124: an AVAILABLE custody asset of this tenant (assignment FK probe).
    pub custody_asset: Uuid,
    /// T-0154 B2: a custody type, an undertaking, a request and an assignment (custody FK probes).
    pub custody_type: Uuid,
    pub custody_undertaking: Uuid,
    pub custody_request: Uuid,
    pub custody_assignment: Uuid,
    /// T-0142: a violation of this tenant (statement / objection FK probes).
    pub violation: Uuid,
    /// T-0148: a task template, a task rule, a task series and a task of this tenant (tasks FK probes).
    pub task_template: Uuid,
    pub company_task: Uuid,
    pub task_rule: Uuid,
    pub task_series: Uuid,
    pub task_rule_run: Uuid,
    pub task: Uuid,
    /// T-0154: a change request and a payment of this tenant's loan (loans lifecycle FK probes).
    pub loan_change_request: Uuid,
    pub loan_payment: Uuid,
    pub loan_skipped_month: Uuid,
    /// T-0279 S4: the type of this tenant's loan (kind LOAN).
    pub loan_type: Uuid,
    /// T-0111: an uploaded file's metadata row (file link FK probe).
    pub file: Uuid,
    /// T-0149: the confirmed February sheet of this tenant and its version (attendance month FK probes).
    pub time_sheet: Uuid,
    pub time_sheet_version: Uuid,
    /// T-0290 (0174): a changed day of that sheet.
    pub time_sheet_difference: Uuid,
    /// T-0200: a work location and a waiting employment change of this tenant (employee file FK probes).
    pub work_location: Uuid,
    pub employment_change: Uuid,
    /// T-0237: an attendance policy of this tenant (policy target FK probe).
    pub time_policy: Uuid,
    /// T-0172: an employee group of this tenant, managed by and naming its employee (group FK probe).
    pub employee_group: Uuid,
    /// T-0238: a company-defined employee field of this tenant (field value FK probes).
    pub custom_field: Uuid,
    /// T-0242: a punch of the tenant's employee and a punch location group (punch places FK probes).
    pub time_punch: Uuid,
    pub punch_location_group: Uuid,
    /// T-0261: a prepared transfer without people, number 800001.
    pub payroll_transfer: Uuid,
    /// T-0152: a DRAFT exit case of this tenant's employee (exit case FK probes).
    pub exit_case: Uuid,
    /// T-0152 S2: a CONFIRMED settlement of this tenant, one of three without a payment (payment fixtures and
    /// FK probes; the table fixture pays the first by id).
    pub eos_settlement: Uuid,
    /// T-0290 (0181): an addition of that settlement (request FK probe).
    pub eos_settlement_entry: Uuid,
    /// T-0290 (0160): a version of the end-of-service rules of this tenant (correction FK probe).
    pub eos_rules: Uuid,
    pub eos_settlement_payment: Uuid,
    pub eos_settlement_payment_reversal: Uuid,
    /// T-0242 S4: the employee's objection to `violation` (legal hold FK probes).
    pub objection: Uuid,
    /// T-0242 S3: the ACTIVE phone of the tenant's employee (device FK probes).
    pub time_device: Uuid,
    /// T-0252 S1: an annual leave entitlement, held by the tenant's employee (entitlement FK probes).
    pub leave_entitlement: Uuid,
    /// T-0249 S1: a business unit (managed by the tenant's employee) and a grade (catalogue FK probes).
    pub business_unit: Uuid,
    pub grade: Uuid,
    /// T-0249 S2: an area (managed by the tenant's employee) above the work location (area FK probes).
    pub area: Uuid,
    /// T-0264 S1: a draft of this tenant and its open pre-hire space (pre-hire FK probes).
    pub employee_draft: Uuid,
    pub prehire_space: Uuid,
    /// T-0173 S2: a notification of the owner and a mail of it (e-mail outbox FK probes).
    pub notification: Uuid,
    pub email_outbox: Uuid,
    /// T-0211 S1: a contract of the tenant's employee (with a probation) and a line of his history; an
    /// undecided review of that contract with an opinion (review FK probes update it).
    pub contract: Uuid,
    pub employment_event: Uuid,
    /// T-0244 S7: an open salary hold (court order) of the tenant's employee.
    pub salary_hold: Uuid,
    /// T-0280 S7: a salary change of his (the key of a correction it made).
    pub contract_pay_change: Uuid,
    /// T-0244 S4 follow-ups: a queued operation of the owner (on a job of its own).
    pub async_operation: Uuid,
    /// T-0250 S1: a pay group (not the default) of the tenant's legal entity.
    pub pay_group: Uuid,
    /// T-0283: a trip policy and a trip city of this tenant (trip policy FK probes).
    pub trip_policy: Uuid,
    pub hour_policy: Uuid,
    pub trip_city: Uuid,
    /// T-0270: an approved business trip with an amount, no run and no days of attendance.
    pub trip: Uuid,
    /// T-0250 S3: an approval chain that belongs to that pay group.
    pub approval_chain: Uuid,
    /// A user who is a member of this tenant only.
    pub only_user: Uuid,
}

pub struct World {
    pub db: TestDb,
    /// Superuser pool on the test database (bypasses RLS): ground truth for counts and row hashes.
    pub admin: PgPool,
    pub a: Tenant,
    pub b: Tenant,
    /// A tenant with no rows in any tenant table.
    pub c: Uuid,
    /// Member of A and of B.
    pub shared_user: Uuid,
    counter: AtomicU32,
}

impl World {
    pub async fn create() -> World {
        let db = TestDb::create().await;
        let admin = db.admin_pool().await;
        let migrator = db.migrator().clone();
        sqlx::query(
            "INSERT INTO permissions (code, module, description) VALUES ($1, 'qa', 'Synthetic isolation-suite permission')",
        )
        .bind(FIXTURE_PERMISSION)
        .execute(&migrator)
        .await
        .expect("fixture permission");

        let a = seed_tenant(&migrator, "a").await;
        let b = seed_tenant(&migrator, "b").await;
        let c = insert_tenant(&migrator, "c", "zz-tenant-c").await;
        let shared_user = insert_user(&migrator, &format!("shared.{}", a.tag)).await;
        for tenant in [&a, &b] {
            insert_membership(&migrator, tenant, shared_user, Some("employee")).await;
        }

        let world = World {
            db,
            admin,
            a,
            b,
            c,
            shared_user,
            counter: AtomicU32::new(0),
        };
        // Every registered table gets at least one row in A and in B through its own fixture.
        for table in TENANT_TABLES {
            for tenant in [&world.a, &world.b] {
                let user = world.fresh_user().await;
                let mut tx = probe::begin(&migrator, Some(&tenant.id.to_string())).await;
                world
                    .insert(
                        &mut tx,
                        table,
                        tenant.id,
                        user,
                        tenant.owner_membership,
                        tenant,
                    )
                    .await
                    .unwrap_or_else(|e| panic!("seed {} for {}: {e}", table.name, tenant.tag));
                // T-0149 (0042): a version is kept only with its confirmation, and one statement cannot
                // insert a sheet and point it at its version.
                sqlx::query(
                    "UPDATE time_sheets s SET current_version_id = v.id FROM time_sheet_versions v \
                     WHERE s.tenant_id = $1 AND v.tenant_id = s.tenant_id AND v.sheet_id = s.id \
                       AND v.version_no > s.version_count",
                )
                .bind(tenant.id)
                .execute(&mut *tx)
                .await
                .expect("confirm the seeded sheet versions");
                tx.commit().await.expect("commit seed");
            }
        }
        for table in TENANT_TABLES {
            for tenant in [&world.a, &world.b] {
                assert!(
                    world.owned_rows(table.name, tenant.id).await > 0,
                    "fixture left {} empty for tenant {}",
                    table.name,
                    tenant.tag
                );
            }
            assert_eq!(world.owned_rows(table.name, world.c).await, 0);
        }
        world
    }

    /// Runs `table`'s insert fixture on `conn` with `tenant_id` (possibly another tenant's) and a
    /// fresh tag; free text gets `marker_of`'s marker.
    pub async fn insert(
        &self,
        conn: &mut PgConnection,
        table: &TenantTable,
        tenant_id: Uuid,
        user: Uuid,
        membership: Uuid,
        marker_of: &Tenant,
    ) -> Result<u64, sqlx::Error> {
        let tag = self.next_tag(marker_of);
        sqlx::query(table.insert)
            .bind(tenant_id)
            .bind(user)
            .bind(membership)
            .bind(tag)
            .bind(&marker_of.marker)
            .execute(conn)
            .await
            .map(|done| done.rows_affected())
    }

    /// A new global user with no membership (the user fixture of `user_memberships`).
    pub async fn fresh_user(&self) -> Uuid {
        let tag = format!("fresh{}", self.counter.fetch_add(1, Ordering::Relaxed));
        insert_user(self.db.migrator(), &format!("{tag}.{}", self.a.tag)).await
    }

    /// A fresh lower-case identifier of `tenant`.
    pub fn next_tag(&self, tenant: &Tenant) -> String {
        format!(
            "{}n{}",
            tenant.tag,
            self.counter.fetch_add(1, Ordering::Relaxed)
        )
    }

    /// Rows of `table` that belong to `tenant` (ground truth, RLS bypassed).
    pub async fn owned_rows(&self, table: &str, tenant: Uuid) -> i64 {
        // Audited: registry table name.
        sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT count(*) FROM {table} WHERE tenant_id = $1"
        )))
        .bind(tenant)
        .fetch_one(&self.admin)
        .await
        .expect("ground-truth count")
    }

    /// One id of `table` owned by `tenant` (the oldest), RLS bypassed.
    pub async fn some_id(&self, table: &str, tenant: Uuid) -> Uuid {
        // Audited: registry table name.
        sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT id FROM {table} WHERE tenant_id = $1 ORDER BY id LIMIT 1"
        )))
        .bind(tenant)
        .fetch_one(&self.admin)
        .await
        .expect("an id of the tenant")
    }

    /// md5 of the whole row `id` of `table` (every column), RLS bypassed.
    pub async fn row_hash(&self, table: &str, id: Uuid) -> Option<String> {
        // Audited: registry table name.
        sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT md5(t::text) FROM {table} t WHERE id = $1"
        )))
        .bind(id)
        .fetch_optional(&self.admin)
        .await
        .expect("row hash")
    }

    /// md5 over every row of `tenant` in `table`, ordered (detects any change in that tenant).
    pub async fn tenant_hash(&self, table: &str, tenant: Uuid) -> String {
        // Audited: registry table name.
        sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT coalesce(md5(string_agg(t::text, '|' ORDER BY t.id)), '') FROM {table} t WHERE tenant_id = $1"
        )))
        .bind(tenant)
        .fetch_one(&self.admin)
        .await
        .expect("tenant hash")
    }

    pub async fn drop(self) {
        self.admin.close().await;
        self.db.drop_database().await;
    }
}

async fn seed_tenant(pool: &PgPool, label: &str) -> Tenant {
    // UUIDv7: the first 12 hex digits are the clock, the last ones random.
    let random = Uuid::now_v7().simple().to_string();
    let marker = format!("zz-tenant-{label}-{random}");
    let tag = format!("zz{label}{}", &random[24..]);
    let id = insert_tenant(pool, label, &marker).await;

    let mut role_ids = BTreeMap::new();
    let mut tx = probe::begin(pool, Some(&id.to_string())).await;
    for code in DEFAULT_ROLES {
        let role: Uuid = sqlx::query_scalar(
            "INSERT INTO roles (tenant_id, code, name_ar, name_en, is_system) VALUES ($1, $2, 'دور', $3, true) RETURNING id",
        )
        .bind(id)
        .bind(code)
        .bind(format!("{code} {marker}"))
        .fetch_one(&mut *tx)
        .await
        .expect("default role");
        role_ids.insert(code, role);
    }
    let only_role_code = format!("only_{tag}");
    sqlx::query("INSERT INTO roles (tenant_id, code, name_ar, name_en) VALUES ($1, $2, 'دور', $3)")
        .bind(id)
        .bind(&only_role_code)
        .bind(&marker)
        .execute(&mut *tx)
        .await
        .expect("tenant-only role");
    let legal_entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', $2) RETURNING id",
    )
    .bind(id)
    .bind(&marker)
    .fetch_one(&mut *tx)
    .await
    .expect("legal entity");
    let job: Uuid = sqlx::query_scalar(
        "INSERT INTO jobs (tenant_id, kind, payload, max_attempts) VALUES ($1, 'demo.echo', jsonb_build_object('marker', $2::text), 1) RETURNING id",
    )
    .bind(id)
    .bind(&marker)
    .fetch_one(&mut *tx)
    .await
    .expect("job");
    let approval_request_type: Uuid = sqlx::query_scalar(
        "INSERT INTO approval_request_types (tenant_id, code, name_ar, name_en) VALUES ($1, $2, 'نوع', $3) RETURNING id",
    )
    .bind(id)
    .bind(format!("type_{tag}"))
    .bind(&marker)
    .fetch_one(&mut *tx)
    .await
    .expect("approval request type");
    let org_unit: Uuid = sqlx::query_scalar(
        "INSERT INTO org_units (tenant_id, name_ar, name_en) VALUES ($1, 'وحدة', $2) RETURNING id",
    )
    .bind(id)
    .bind(&marker)
    .fetch_one(&mut *tx)
    .await
    .expect("org unit");
    let position: Uuid = sqlx::query_scalar(
        "INSERT INTO positions (tenant_id, title_ar, title_en) VALUES ($1, 'وظيفة', $2) RETURNING id",
    )
    .bind(id)
    .bind(&marker)
    .fetch_one(&mut *tx)
    .await
    .expect("position");
    let employee: Uuid = sqlx::query_scalar(
        "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, family_name_en, \
           nationality, gender, hire_date, legal_entity_id, org_unit_id, position_id) \
         VALUES ($1, $3, 'أ', 'ب', $2, 'B', 'SAU', 'MALE', DATE '2026-01-01', $4, $5, $6) RETURNING id",
    )
    .bind(id)
    .bind(&marker)
    .bind(format!("seed_{tag}"))
    .bind(legal_entity)
    .bind(org_unit)
    .bind(position)
    .fetch_one(&mut *tx)
    .await
    .expect("employee");
    let leave_type: Uuid = sqlx::query_scalar(
        "INSERT INTO leave_types (tenant_id, code, effective_from, name_ar, name_en, balance_rule, day_count) \
         VALUES ($1, $2, DATE '2026-01-01', 'نوع', $3, 'NONE', 'CALENDAR') RETURNING id",
    )
    .bind(id)
    .bind(format!("seed_{tag}"))
    .bind(&marker)
    .fetch_one(&mut *tx)
    .await
    .expect("leave type");
    // T-0221: an approved leave that can be taken back (cancelled_by FK probe; 0085 year-end correction probe).
    let leave_request: Uuid = sqlx::query_scalar(
        "INSERT INTO leave_requests (tenant_id, employee_id, leave_type_id, leave_type_code, start_date, end_date, \
         days, pay_breakdown, note, status, decided_at) \
         VALUES ($1, $2, $3, $4, DATE '2026-04-01', DATE '2026-04-01', 1, '[]', $5, 'APPROVED', now()) RETURNING id",
    )
    .bind(id)
    .bind(employee)
    .bind(leave_type)
    .bind(format!("seed_{tag}"))
    .bind(&marker)
    .fetch_one(&mut *tx)
    .await
    .expect("approved leave");
    // T-0207: an approved short absence that can be taken back (withdrawn_by FK probe).
    sqlx::query(
        "INSERT INTO time_short_absences (tenant_id, employee_id, work_date, starts_at, ends_at, minutes, \
         month_minutes, reason, status, decided_at) \
         VALUES ($1, $2, DATE '2026-04-05', TIMESTAMPTZ '2026-04-05 05:00Z', TIMESTAMPTZ '2026-04-05 06:00Z', 60, 60, \
         $3, 'APPROVED', now())",
    )
    .bind(id)
    .bind(employee)
    .bind(&marker)
    .execute(&mut *tx)
    .await
    .expect("approved short absence");
    // T-0207 slice 2: an approved overtime request that can be taken back (withdrawn_by FK probe).
    sqlx::query(
        "INSERT INTO time_overtime_requests (tenant_id, employee_id, work_date, minutes, reason, status, decided_at) \
         VALUES ($1, $2, DATE '2026-04-05', 60, $3, 'APPROVED', now())",
    )
    .bind(id)
    .bind(employee)
    .bind(&marker)
    .execute(&mut *tx)
    .await
    .expect("approved overtime request");
    let shift: Uuid = sqlx::query_scalar(
        "INSERT INTO time_shifts (tenant_id, code, name_ar, name_en, start_time, end_time, work_days) \
         VALUES ($1, $2, 'وردية', $3, TIME '08:00', TIME '17:00', '{1,2,3,4,7}') RETURNING id",
    )
    .bind(id)
    .bind(format!("SEED_{}", tag.to_uppercase()))
    .bind(&marker)
    .fetch_one(&mut *tx)
    .await
    .expect("shift");
    let today_alert: Uuid = sqlx::query_scalar(
        "INSERT INTO today_alerts (tenant_id, kind, threshold_days, employee_id, subject_id, due_date) \
         VALUES ($1, 'CONTRACT_ENDING', 30, $2, gen_random_uuid(), DATE '2027-01-01') RETURNING id",
    )
    .bind(id)
    .bind(employee)
    .fetch_one(&mut *tx)
    .await
    .expect("today alert");
    let payroll_run: Uuid = sqlx::query_scalar(
        "INSERT INTO payroll_runs (tenant_id, legal_entity_id, period_start, period_end) \
         VALUES ($1, $2, DATE '2026-02-01', DATE '2026-02-28') RETURNING id",
    )
    .bind(id)
    .bind(legal_entity)
    .fetch_one(&mut *tx)
    .await
    .expect("payroll run");
    // T-0150: eight locked months with a payslip of the employee. A payment needs one, and an INSERT fixture
    // cannot lock a run: it takes the first month that is not paid yet. Their ids sort last, so whoever takes
    // the first run of the tenant still gets the DRAFT one above.
    for statement in [
        "INSERT INTO payroll_runs (id, tenant_id, legal_entity_id, period_start, period_end) \
         SELECT overlay(gen_random_uuid()::text PLACING 'ffffffff' FROM 1 FOR 8)::uuid, e.tenant_id, \
         e.legal_entity_id, m::date, (m + interval '1 month - 1 day')::date FROM employees e, \
         generate_series(TIMESTAMP '2025-01-01', TIMESTAMP '2025-08-01', interval '1 month') AS m \
         WHERE e.tenant_id = $1 AND e.id = $2",
        "INSERT INTO payroll_payslips (tenant_id, run_id, employee_id, employee_code, days_in_period, employed_days, \
         gross_amount, deduction_amount, net_amount, employer_contribution, lines, facts) \
         SELECT r.tenant_id, r.id, $2, 'QA1', 30, 30, 100, 0, 100, 0, '[]', '{}' FROM payroll_runs r \
         WHERE r.tenant_id = $1 AND r.period_start < DATE '2026-01-01'",
        "UPDATE payroll_runs SET status = 'CALCULATED', calculated_at = now() \
         WHERE tenant_id = $1 AND period_start < DATE '2026-01-01'",
        "UPDATE payroll_runs SET status = 'REVIEWED', reviewed_at = now() \
         WHERE tenant_id = $1 AND period_start < DATE '2026-01-01'",
        "UPDATE payroll_runs SET status = 'APPROVED', approved_at = now() \
         WHERE tenant_id = $1 AND period_start < DATE '2026-01-01'",
        "UPDATE payroll_runs SET status = 'LOCKED', locked_at = now() \
         WHERE tenant_id = $1 AND period_start < DATE '2026-01-01'",
    ] {
        sqlx::query(statement)
            .bind(id)
            .bind(employee)
            .execute(&mut *tx)
            .await
            .expect("locked payroll runs");
    }
    let loan: Uuid = sqlx::query_scalar(
        "INSERT INTO loans (tenant_id, employee_id, kind, principal, installment_count, first_month) \
         VALUES ($1, $2, 'LOAN', 1000, 1, DATE '2027-01-01') RETURNING id",
    )
    .bind(id)
    .bind(employee)
    .fetch_one(&mut *tx)
    .await
    .expect("loan");
    let letter_template: Uuid = sqlx::query_scalar(
        "INSERT INTO letter_templates (tenant_id, letter_type, language, title, body) \
         VALUES ($1, 'SALARY_CERTIFICATE', 'AR', 'Fixture', 'Fixture {{employee.name}}') RETURNING id",
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await
    .expect("letter template");
    let letter_kind_code = format!("co_only_{tag}");
    sqlx::query(
        "INSERT INTO letter_kinds (tenant_id, code, origin, name_ar, name_en) \
         VALUES ($1, $2, 'COMPANY', 'نوع خطاب', $3)",
    )
    .bind(id)
    .bind(&letter_kind_code)
    .bind(&marker)
    .execute(&mut *tx)
    .await
    .expect("letter kind");
    let letter_template_version: Uuid = sqlx::query_scalar(
        "INSERT INTO letter_template_versions (tenant_id, kind_code, language, version_no, title, body) \
         VALUES ($1, $2, 'EN', 1, $3, 'Fixture {{employee.name}}') RETURNING id",
    )
    .bind(id)
    .bind(&letter_kind_code)
    .bind(&marker)
    .fetch_one(&mut *tx)
    .await
    .expect("letter template version");
    let letter_number_series: Uuid = sqlx::query_scalar(
        "INSERT INTO letter_number_series (tenant_id, prefix, year_basis, padding) \
         VALUES ($1, 'SEED', 'GREGORIAN', 4) RETURNING id",
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await
    .expect("letter number series");
    let custody_asset: Uuid = sqlx::query_scalar(
        "INSERT INTO custody_assets (tenant_id, asset_code, category, name) \
         VALUES ($1, $2, 'LAPTOP', $3) RETURNING id",
    )
    .bind(id)
    .bind(format!("SEED_{}", tag.to_uppercase()))
    .bind(&marker)
    .fetch_one(&mut *tx)
    .await
    .expect("custody asset");
    // HR has still to tell him of it: who told him can only be written then (T-0327).
    let violation: Uuid = sqlx::query_scalar(
        "INSERT INTO discipline_violations (tenant_id, employee_id, violation_code, occurred_on, discovered_on, \
         prior_count, occurrence, penalty_kind, daily_wage, deduction_amount, investigation_notes, statement_due_on, tell_by_task) \
         VALUES ($1, $2, 'seed', DATE '2026-03-01', DATE '2026-03-01', 0, 1, 'WRITTEN_WARNING', 0, 0, $3, DATE '2026-03-06', true) RETURNING id",
    )
    .bind(id)
    .bind(employee)
    .bind(&marker)
    .fetch_one(&mut *tx)
    .await
    .expect("violation");
    tx.commit().await.expect("commit roles");

    let mut tenant = Tenant {
        id,
        marker,
        tag,
        owner_user: Uuid::nil(),
        owner_membership: Uuid::nil(),
        bare_membership: Uuid::nil(),
        role_ids,
        only_role_code,
        legal_entity,
        job,
        approval_request_type,
        approval_request: Uuid::nil(),
        org_unit,
        position,
        employee,
        leave_type,
        leave_request,
        shift,
        payroll_run,
        loan,
        letter_template,
        letter_kind_code,
        letter_template_version,
        letter_number_series,
        today_alert,
        custody_asset,
        custody_type: Uuid::nil(),
        custody_undertaking: Uuid::nil(),
        custody_request: Uuid::nil(),
        custody_assignment: Uuid::nil(),
        violation,
        task_template: Uuid::nil(),
        company_task: Uuid::nil(),
        task_rule: Uuid::nil(),
        task_series: Uuid::nil(),
        task_rule_run: Uuid::nil(),
        task: Uuid::nil(),
        loan_change_request: Uuid::nil(),
        loan_payment: Uuid::nil(),
        loan_skipped_month: Uuid::nil(),
        loan_type: Uuid::nil(),
        file: Uuid::nil(),
        time_sheet: Uuid::nil(),
        time_sheet_version: Uuid::nil(),
        time_sheet_difference: Uuid::nil(),
        work_location: Uuid::nil(),
        employment_change: Uuid::nil(),
        time_policy: Uuid::nil(),
        employee_group: Uuid::nil(),
        custom_field: Uuid::nil(),
        time_punch: Uuid::nil(),
        punch_location_group: Uuid::nil(),
        payroll_transfer: Uuid::nil(),
        exit_case: Uuid::nil(),
        eos_settlement: Uuid::nil(),
        eos_settlement_entry: Uuid::nil(),
        eos_rules: Uuid::nil(),
        eos_settlement_payment: Uuid::nil(),
        eos_settlement_payment_reversal: Uuid::nil(),
        objection: Uuid::nil(),
        time_device: Uuid::nil(),
        leave_entitlement: Uuid::nil(),
        business_unit: Uuid::nil(),
        grade: Uuid::nil(),
        area: Uuid::nil(),
        employee_draft: Uuid::nil(),
        prehire_space: Uuid::nil(),
        notification: Uuid::nil(),
        email_outbox: Uuid::nil(),
        contract: Uuid::nil(),
        employment_event: Uuid::nil(),
        salary_hold: Uuid::nil(),
        contract_pay_change: Uuid::nil(),
        async_operation: Uuid::nil(),
        pay_group: Uuid::nil(),
        trip_policy: Uuid::nil(),
        hour_policy: Uuid::nil(),
        trip_city: Uuid::nil(),
        trip: Uuid::nil(),
        approval_chain: Uuid::nil(),
        only_user: Uuid::nil(),
    };
    for code in DEFAULT_ROLES {
        let user = insert_user(pool, &format!("{code}.{}", tenant.tag)).await;
        let membership = insert_membership(pool, &tenant, user, Some(code)).await;
        if code == "owner" {
            tenant.owner_user = user;
            tenant.owner_membership = membership;
            tenant.only_user = user;
        }
    }
    let bare = insert_user(pool, &format!("bare.{}", tenant.tag)).await;
    tenant.bare_membership = insert_membership(pool, &tenant, bare, None).await;
    let mut tx = probe::begin(pool, Some(&id.to_string())).await;
    tenant.approval_request = sqlx::query_scalar(
        "INSERT INTO approval_requests (tenant_id, request_type_id, requester_membership_id, subject_ref, chain_id, \
         chain_version, steps, current_step, assignee_role_code, facts) \
         VALUES ($1, $2, $3, $3, gen_random_uuid(), 1, '[]', 1, 'owner', jsonb_build_object('marker', $4::text)) RETURNING id",
    )
    .bind(id)
    .bind(tenant.approval_request_type)
    .bind(tenant.owner_membership)
    .bind(&tenant.marker)
    .fetch_one(&mut *tx)
    .await
    .expect("approval request");
    // T-0154 B2: a type, an undertaking, a request and an assignment of its own asset (custody FK probes).
    (tenant.custody_type, tenant.custody_undertaking) = sqlx::query_as(
        "WITH t AS (INSERT INTO custody_types (tenant_id, category, name_ar, name_en) \
                    VALUES ($1, 'VEHICLE', 'نوع', $2) RETURNING id), \
              u AS (INSERT INTO custody_undertakings (tenant_id, version, text_ar, text_en) \
                    VALUES ($1, 1, $2 || ' undertaking', $2 || ' undertaking') RETURNING id) \
         SELECT t.id, u.id FROM t, u",
    )
    .bind(id)
    .bind(&tenant.marker)
    .fetch_one(&mut *tx)
    .await
    .expect("custody type and undertaking");
    tenant.custody_request = sqlx::query_scalar(
        "INSERT INTO custody_requests (tenant_id, employee_id, kind, type_id, wanted_on, reason, \
         requested_by_membership_id) VALUES ($1, $2, 'ISSUE', $3, DATE '2027-01-01', $4, $5) RETURNING id",
    )
    .bind(id)
    .bind(tenant.employee)
    .bind(tenant.custody_type)
    .bind(&tenant.marker)
    .bind(tenant.owner_membership)
    .fetch_one(&mut *tx)
    .await
    .expect("custody request");
    tenant.custody_assignment = sqlx::query_scalar(
        "WITH a AS (INSERT INTO custody_assets (tenant_id, asset_code, category, name) \
                    VALUES ($1, 'SEED_HELD', 'KEY', $3) RETURNING id) \
         INSERT INTO custody_assignments (tenant_id, asset_id, employee_id, assigned_on, condition_out) \
         SELECT $1, a.id, $2, DATE '2026-02-01', 'GOOD' FROM a RETURNING id",
    )
    .bind(id)
    .bind(tenant.employee)
    .bind(&tenant.marker)
    .fetch_one(&mut *tx)
    .await
    .expect("custody assignment");
    // T-0154 B3: an undecided damage case of it (damage FK probes).
    sqlx::query(
        "INSERT INTO custody_damage_cases (tenant_id, assignment_id, employee_id, cause, description, estimated_cost, \
         opened_by_membership_id) VALUES ($1, $2, $3, 'DAMAGED', $4 || ' damage', 1000, $5)",
    )
    .bind(id)
    .bind(tenant.custody_assignment)
    .bind(tenant.employee)
    .bind(&tenant.marker)
    .bind(tenant.owner_membership)
    .execute(&mut *tx)
    .await
    .expect("custody damage case");
    // T-0148: a template, a rule, a series and a task of this tenant (tasks FK probes).
    tenant.task_template = sqlx::query_scalar(
        "INSERT INTO task_templates (tenant_id, name_ar, name_en, title_pattern) \
         VALUES ($1, 'قالب', $2, $2) RETURNING id",
    )
    .bind(id)
    .bind(&tenant.marker)
    .fetch_one(&mut *tx)
    .await
    .expect("task template");
    tenant.company_task = sqlx::query_scalar(
        "INSERT INTO company_tasks (tenant_id, module, name_ar, name_en, due_days, assignee_kind, assignee_membership_id) \
         VALUES ($1, 'GENERAL', 'مهمة', $2, 3, 'PERSON', $3) RETURNING id",
    )
    .bind(id)
    .bind(&tenant.marker)
    .bind(tenant.owner_membership)
    .fetch_one(&mut *tx)
    .await
    .expect("company task");
    tenant.task_rule = sqlx::query_scalar(
        "INSERT INTO task_rules (tenant_id, event_code, name_ar, name_en, lines, enabled) \
         VALUES ($1, 'REQUEST_APPROVED', 'قاعدة', $2, jsonb_build_array(jsonb_build_object('title', $2::text)), false) \
         RETURNING id",
    )
    .bind(id)
    .bind(&tenant.marker)
    .fetch_one(&mut *tx)
    .await
    .expect("task rule");
    tenant.task_rule_run = sqlx::query_scalar(
        "INSERT INTO task_rule_runs (tenant_id, rule_id, event_code, source_ref, outcome, plan) \
         VALUES ($1, $2, 'REQUEST_APPROVED', gen_random_uuid(), 'MATCHED', \
         jsonb_build_object('lines', jsonb_build_array(jsonb_build_object('title', $3::text)))) RETURNING id",
    )
    .bind(id)
    .bind(tenant.task_rule)
    .bind(&tenant.marker)
    .fetch_one(&mut *tx)
    .await
    .expect("task rule run");
    tenant.task_series = sqlx::query_scalar(
        "INSERT INTO task_series (tenant_id, creator_membership_id, frequency, next_due_on, lead_days) \
         VALUES ($1, $2, 'DAILY', DATE '2026-12-31', 3) RETURNING id",
    )
    .bind(id)
    .bind(tenant.owner_membership)
    .fetch_one(&mut *tx)
    .await
    .expect("task series");
    tenant.task = sqlx::query_scalar(
        "INSERT INTO tasks (tenant_id, number, title, source, creator_membership_id, assignee_membership_id, proof_mode) \
         VALUES ($1, 'TSK-9999-999999', $2, 'MANUAL', $3, $3, 'SELF') RETURNING id",
    )
    .bind(id)
    .bind(&tenant.marker)
    .bind(tenant.owner_membership)
    .fetch_one(&mut *tx)
    .await
    .expect("task");
    // T-0154: a change request and a payment of this tenant's loan.
    tenant.loan_change_request = sqlx::query_scalar(
        "INSERT INTO loan_change_requests (tenant_id, loan_id, employee_id, kind, reason, requested_by_membership_id) \
         VALUES ($1, $2, $3, 'POSTPONE', $4, $5) RETURNING id",
    )
    .bind(id)
    .bind(tenant.loan)
    .bind(tenant.employee)
    .bind(&tenant.marker)
    .bind(tenant.owner_membership)
    .fetch_one(&mut *tx)
    .await
    .expect("loan change request");
    // T-0196: an approved early payment that can be closed (written as the table owner).
    sqlx::query(
        "INSERT INTO loan_change_requests (tenant_id, loan_id, employee_id, kind, reason, requested_by_membership_id, \
         status, decided_at) VALUES ($1, $2, $3, 'SETTLE', $4, $5, 'APPROVED', now())",
    )
    .bind(id)
    .bind(tenant.loan)
    .bind(tenant.employee)
    .bind(&tenant.marker)
    .bind(tenant.owner_membership)
    .execute(&mut *tx)
    .await
    .expect("approved early payment");
    tenant.loan_payment = sqlx::query_scalar(
        "INSERT INTO loan_payments (tenant_id, loan_id, amount, paid_on, method, effect, note, recorded_by_membership_id) \
         VALUES ($1, $2, 100, DATE '2027-01-15', 'CASH', 'FULL', $3, $4) RETURNING id",
    )
    .bind(id)
    .bind(tenant.loan)
    .bind(&tenant.marker)
    .bind(tenant.owner_membership)
    .fetch_one(&mut *tx)
    .await
    .expect("loan payment");
    // T-0279 S4: the ready type the trigger of 0130 gave the loan.
    tenant.loan_type =
        sqlx::query_scalar("SELECT loan_type_id FROM loans WHERE tenant_id = $1 AND id = $2")
            .bind(id)
            .bind(tenant.loan)
            .fetch_one(&mut *tx)
            .await
            .expect("loan type");
    // T-0279: a skipped month of this tenant's loan.
    tenant.loan_skipped_month = sqlx::query_scalar(
        "INSERT INTO loan_skipped_months (tenant_id, loan_id, month, amount, counted, skipped_by_membership_id) \
         VALUES ($1, $2, DATE '2026-12-01', 1000, false, $3) RETURNING id",
    )
    .bind(id)
    .bind(tenant.loan)
    .bind(tenant.owner_membership)
    .fetch_one(&mut *tx)
    .await
    .expect("skipped loan month");
    // T-0279 S3: a text added to it.
    sqlx::query(
        "INSERT INTO loan_additions (tenant_id, loan_id, field, body, added_by_membership_id) \
         VALUES ($1, $2, 'GUARANTORS', $3, $4)",
    )
    .bind(id)
    .bind(tenant.loan)
    .bind(&tenant.marker)
    .bind(tenant.owner_membership)
    .execute(&mut *tx)
    .await
    .expect("loan addition");
    tenant.file = sqlx::query_scalar(
        "INSERT INTO files (tenant_id, owner_type, owner_id, file_name, content_type, size_bytes, sha256, \
         uploaded_by_membership_id) VALUES ($1, 'qa_record', gen_random_uuid(), $2, 'application/pdf', 10, \
         sha256('synthetic'::bytea), $3) RETURNING id",
    )
    .bind(id)
    .bind(&tenant.marker)
    .bind(tenant.owner_membership)
    .fetch_one(&mut *tx)
    .await
    .expect("file");
    // T-0149: a confirmed attendance sheet (late facts need one).
    tenant.time_sheet = sqlx::query_scalar(
        "INSERT INTO time_sheets (tenant_id, legal_entity_id, month) VALUES ($1, $2, DATE '2026-02-01') RETURNING id",
    )
    .bind(id)
    .bind(tenant.legal_entity)
    .fetch_one(&mut *tx)
    .await
    .expect("attendance sheet");
    tenant.time_sheet_version = sqlx::query_scalar(
        "INSERT INTO time_sheet_versions (tenant_id, sheet_id, version_no, closed_through, policy, \
         confirmed_by_membership_id) VALUES ($1, $2, 1, DATE '2026-02-28', jsonb_build_object('marker', $3::text), $4) \
         RETURNING id",
    )
    .bind(id)
    .bind(tenant.time_sheet)
    .bind(&tenant.marker)
    .bind(tenant.owner_membership)
    .fetch_one(&mut *tx)
    .await
    .expect("attendance sheet version");
    sqlx::query("UPDATE time_sheets SET current_version_id = $2 WHERE id = $1")
        .bind(tenant.time_sheet)
        .bind(tenant.time_sheet_version)
        .execute(&mut *tx)
        .await
        .expect("confirm the attendance sheet");
    tenant.time_sheet_difference = sqlx::query_scalar(
        "INSERT INTO time_sheet_differences (tenant_id, version_id, employee_id, work_date, cause, day_after) \
         SELECT $1, $2, id, DATE '2026-02-25', 'PUNCH', jsonb_build_object('marker', $3::text) FROM employees \
         WHERE tenant_id = $1 ORDER BY id LIMIT 1 RETURNING id",
    )
    .bind(id)
    .bind(tenant.time_sheet_version)
    .bind(&tenant.marker)
    .fetch_one(&mut *tx)
    .await
    .expect("a changed attendance day");
    // T-0237: an attendance policy covering the tenant's employee.
    tenant.time_policy = sqlx::query_scalar(
        "INSERT INTO time_policies (tenant_id, kind, name, position, applies_to_all, rules) \
         VALUES ($1, 'PUNCH_CORRECTION', $2, 1, false, '{}'::jsonb) RETURNING id",
    )
    .bind(id)
    .bind(&tenant.marker)
    .fetch_one(&mut *tx)
    .await
    .expect("time policy");
    sqlx::query(
        "INSERT INTO time_policy_targets (tenant_id, policy_id, employee_id) VALUES ($1, $2, $3)",
    )
    .bind(id)
    .bind(tenant.time_policy)
    .bind(employee)
    .execute(&mut *tx)
    .await
    .expect("time policy target");
    // T-0172: a group managed by the tenant's employee, who is also named in it.
    tenant.employee_group = sqlx::query_scalar(
        "INSERT INTO employee_groups (tenant_id, name_ar, name_en, kind, manager_employee_id) \
         VALUES ($1, 'مجموعة', $2, 'STATIC', $3) RETURNING id",
    )
    .bind(id)
    .bind(&tenant.marker)
    .bind(employee)
    .fetch_one(&mut *tx)
    .await
    .expect("employee group");
    sqlx::query(
        "INSERT INTO employee_group_people (tenant_id, group_id, employee_id, mode) \
         VALUES ($1, $2, $3, 'INCLUDE')",
    )
    .bind(id)
    .bind(tenant.employee_group)
    .bind(employee)
    .execute(&mut *tx)
    .await
    .expect("employee group person");
    // T-0240: the same employee is also an extra manager of the group.
    sqlx::query(
        "INSERT INTO employee_group_managers (tenant_id, group_id, employee_id) VALUES ($1, $2, $3)",
    )
    .bind(id)
    .bind(tenant.employee_group)
    .bind(employee)
    .execute(&mut *tx)
    .await
    .expect("employee group manager");
    // T-0238: a company field of this tenant.
    tenant.custom_field = sqlx::query_scalar(
        "INSERT INTO employee_field_definitions (tenant_id, field_type, category, label_ar, label_en, position) \
         VALUES ($1, 'YES_NO', 'JOB', 'حقل', $2, 1) RETURNING id",
    )
    .bind(id)
    .bind(&tenant.marker)
    .fetch_one(&mut *tx)
    .await
    .expect("custom field");
    // T-0261: a prepared transfer of a locked month.
    tenant.payroll_transfer = sqlx::query_scalar(
        "INSERT INTO payroll_transfers (tenant_id, number, run_id, way, state, recorded_singly, created_by_membership_id) \
         SELECT $1, 800001, id, 'DIRECT', 'PREPARED', true, $2 FROM payroll_runs \
         WHERE tenant_id = $1 AND payments_tracked ORDER BY period_start LIMIT 1 RETURNING id",
    )
    .bind(id)
    .bind(tenant.owner_membership)
    .fetch_one(&mut *tx)
    .await
    .expect("prepared transfer");
    // T-0152: a DRAFT exit case of the tenant's employee.
    tenant.exit_case = sqlx::query_scalar(
        "INSERT INTO exit_cases (tenant_id, employee_id, initiated_by, legal_reason, notice_date, last_working_day, \
         notice_required_days, notice_given_days) \
         VALUES ($1, $2, 'NONE', 'RETIREMENT', DATE '2026-12-01', DATE '2026-12-31', 0, 30) RETURNING id",
    )
    .bind(id)
    .bind(tenant.employee)
    .fetch_one(&mut *tx)
    .await
    .expect("exit case");
    // T-0152 S2: five CONFIRMED settlements, each of an employee of its own (one open settlement per employee).
    // A payment needs a CONFIRMED one and an INSERT fixture cannot confirm it. The owner moves the status the
    // way the approval decision does. Their ids sort last, so whoever takes the first settlement of the tenant
    // still gets a DRAFT one (a CONFIRMED row refuses every UPDATE).
    let settlements: Vec<Uuid> = sqlx::query_scalar(
        "WITH e AS (INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
           family_name_en, nationality, gender, hire_date, legal_entity_id) \
         SELECT o.tenant_id, 'QS' || n, 'أ', 'ب', $3, 'B', 'SAU', 'MALE', DATE '2026-01-01', o.legal_entity_id \
         FROM employees o, generate_series(1, 5) AS n WHERE o.tenant_id = $1 AND o.id = $2 RETURNING tenant_id, id) \
         INSERT INTO eos_settlements (id, tenant_id, employee_id, termination_type, last_working_day, service_days, \
           wage_base, award_amount, leave_encashment, loan_deduction, net_amount, calculation) \
         SELECT overlay(gen_random_uuid()::text PLACING 'ffffffff' FROM 1 FOR 8)::uuid, tenant_id, id, 'CONTRACT_END', DATE '2026-12-31', 365, 100, 100, 0, 0, 100, '{}' FROM e RETURNING id",
    )
    .bind(id)
    .bind(tenant.employee)
    .bind(&tenant.marker)
    .fetch_all(&mut *tx)
    .await
    .expect("settlements to pay");
    // T-0290 (0181): while it is a draft; the amount is in no sum, the database does not check that.
    // Its id sorts last as theirs do: whoever takes the first entry gets one of a DRAFT, which takes an UPDATE.
    tenant.eos_settlement_entry = sqlx::query_scalar(
        "INSERT INTO eos_settlement_entries (id, tenant_id, settlement_id, kind, code, name_ar, amount, note, idempotency_key, \
           created_by_membership_id) \
         VALUES (overlay(gen_random_uuid()::text PLACING 'ffffffff' FROM 1 FOR 8)::uuid, $1, $2, 'ADDITION', 'SYNTHETIC', 'إضافة', 100, left($3, 300), gen_random_uuid(), $4) RETURNING id",
    )
    .bind(id)
    .bind(settlements.iter().max().expect("a settlement"))
    .bind(&tenant.marker)
    .bind(tenant.owner_membership)
    .fetch_one(&mut *tx)
    .await
    .expect("settlement entry");
    for status in ["PENDING_APPROVAL", "CONFIRMED"] {
        sqlx::query("UPDATE eos_settlements SET status = $3, confirmed_at = CASE WHEN $3 = 'CONFIRMED' THEN now() END \
             WHERE tenant_id = $1 AND id = ANY($2)",
        )
            .bind(id)
            .bind(&settlements)
            .bind(status)
            .execute(&mut *tx)
            .await
            .expect("confirm settlements");
    }
    tenant.eos_settlement = *settlements.iter().max().expect("a settlement");
    // T-0290 (0160): a version of the rules on a day no other fixture row takes.
    tenant.eos_rules = sqlx::query_scalar(
        "INSERT INTO eos_rules (tenant_id, effective_from, rules) VALUES ($1, DATE '2029-01-01', jsonb_build_object('note', $2::text)) \
         RETURNING id",
    )
    .bind(id)
    .bind(&tenant.marker)
    .fetch_one(&mut *tx)
    .await
    .expect("eos rules");
    // T-0152 (0123): two of them are paid, the second payment is reversed; the others stay unpaid.
    let mut to_pay = settlements.iter().filter(|s| **s != tenant.eos_settlement);
    for reversed in [false, true] {
        let payment: Uuid = sqlx::query_scalar(
            "INSERT INTO eos_settlement_payments (tenant_id, settlement_id, amount, paid_on, method, reference, \
             payee_note, recorded_by_membership_id) \
             VALUES ($1, $2, 100, DATE '2026-12-31', 'BANK_TRANSFER', 'TRX-0', left($3, 300), $4) RETURNING id",
        )
        .bind(id)
        .bind(to_pay.next().expect("a settlement to pay"))
        .bind(&tenant.marker)
        .bind(tenant.owner_membership)
        .fetch_one(&mut *tx)
        .await
        .expect("settlement payment");
        if !reversed {
            tenant.eos_settlement_payment = payment;
            continue;
        }
        tenant.eos_settlement_payment_reversal = sqlx::query_scalar(
            "INSERT INTO eos_settlement_payment_reversals (tenant_id, settlement_id, payment_id, reason, \
             idempotency_key, reversed_by_membership_id) \
             SELECT tenant_id, settlement_id, id, left('Synthetic reason ' || $3, 300), gen_random_uuid(), $4 \
             FROM eos_settlement_payments WHERE tenant_id = $1 AND id = $2 RETURNING id",
        )
        .bind(id)
        .bind(payment)
        .bind(&tenant.marker)
        .bind(tenant.owner_membership)
        .fetch_one(&mut *tx)
        .await
        .expect("settlement payment reversal");
    }
    // T-0257: a waiting resignation request of the tenant's employee (the FK probes change it).
    sqlx::query(
        "INSERT INTO resignation_requests (tenant_id, employee_id, requested_on, last_working_day, reason_code, \
         notice_required_days, notice_given_days, notice_shortfall_days) \
         VALUES ($1, $2, DATE '2026-12-01', DATE '2026-12-31', 'PERSONAL', 30, 30, 0)",
    )
    .bind(id)
    .bind(tenant.employee)
    .execute(&mut *tx)
    .await
    .expect("resignation request");
    // T-0242 S4: the employee's objection to the seed violation.
    tenant.objection = sqlx::query_scalar(
        "INSERT INTO discipline_objections (tenant_id, violation_id, employee_id, filed_by_membership_id, text, \
         objection_deadline, answer_due_on) VALUES ($1, $2, $3, $4, $5, DATE '2026-12-31', DATE '2027-01-15') RETURNING id",
    )
    .bind(id)
    .bind(tenant.violation)
    .bind(tenant.employee)
    .bind(tenant.owner_membership)
    .bind(&tenant.marker)
    .fetch_one(&mut *tx)
    .await
    .expect("objection");
    // T-0242 S4: an open legal hold on the employee (the lift FK probe updates it).
    sqlx::query(
        "INSERT INTO privacy_legal_holds (tenant_id, employee_id, source, reason, placed_by_membership_id) \
         VALUES ($1, $2, 'MANUAL', $3, $4)",
    )
    .bind(id)
    .bind(tenant.employee)
    .bind(&tenant.marker)
    .bind(tenant.owner_membership)
    .execute(&mut *tx)
    .await
    .expect("legal hold");
    // T-0200: one row per table of the employee file.
    tenant.work_location = sqlx::query_scalar(
        "INSERT INTO work_locations (tenant_id, name_ar, name_en) VALUES ($1, 'موقع', $2) RETURNING id",
    )
    .bind(id)
    .bind(&tenant.marker)
    .fetch_one(&mut *tx)
    .await
    .expect("work location");
    tenant.employment_change = sqlx::query_scalar(
        "INSERT INTO employment_changes (tenant_id, employee_id, effective_date, reason, fields, work_location_id, \
         requested_by_membership_id) VALUES ($1, $2, DATE '2027-01-01', $3, '{WORK_LOCATION}', $4, $5) RETURNING id",
    )
    .bind(id)
    .bind(tenant.employee)
    .bind(&tenant.marker)
    .bind(tenant.work_location)
    .bind(tenant.owner_membership)
    .fetch_one(&mut *tx)
    .await
    .expect("employment change");
    // T-0249 S1: a business unit managed by the employee, and a grade.
    tenant.business_unit = sqlx::query_scalar(
        "INSERT INTO business_units (tenant_id, name_ar, name_en, manager_employee_id) \
         VALUES ($1, 'وحدة عمل', $2, $3) RETURNING id",
    )
    .bind(id)
    .bind(&tenant.marker)
    .bind(tenant.employee)
    .fetch_one(&mut *tx)
    .await
    .expect("business unit");
    tenant.grade = sqlx::query_scalar(
        "INSERT INTO grades (tenant_id, name_ar, name_en, sort_order) VALUES ($1, 'درجة', $2, 1) RETURNING id",
    )
    .bind(id)
    .bind(&tenant.marker)
    .fetch_one(&mut *tx)
    .await
    .expect("grade");
    // T-0249 S2: an area managed by the employee, with the work location under it.
    tenant.area = sqlx::query_scalar(
        "INSERT INTO areas (tenant_id, name_ar, name_en, country, manager_employee_id) \
         VALUES ($1, 'منطقة', $2, 'SAU', $3) RETURNING id",
    )
    .bind(id)
    .bind(&tenant.marker)
    .bind(tenant.employee)
    .fetch_one(&mut *tx)
    .await
    .expect("area");
    sqlx::query("UPDATE work_locations SET area_id = $2 WHERE tenant_id = $1 AND id = $3")
        .bind(id)
        .bind(tenant.area)
        .bind(tenant.work_location)
        .execute(&mut *tx)
        .await
        .expect("work location area");
    // T-0242: a punch of the tenant's employee and a location group naming the work location.
    tenant.time_punch = sqlx::query_scalar(
        "INSERT INTO time_punches (tenant_id, employee_id, punched_at, direction, source) \
         VALUES ($1, $2, TIMESTAMPTZ '2026-02-06 05:00Z', 'IN', 'MANUAL') RETURNING id",
    )
    .bind(id)
    .bind(tenant.employee)
    .fetch_one(&mut *tx)
    .await
    .expect("punch");
    // T-0242 S3: the employee's phone, bound by itself.
    tenant.time_device = sqlx::query_scalar(
        "INSERT INTO time_devices (tenant_id, employee_id, key_hash, status, origin, bound_at) \
         VALUES ($1, $2, sha256(convert_to($3, 'UTF8')), 'ACTIVE', 'FIRST_BIND', now()) RETURNING id",
    )
    .bind(id)
    .bind(tenant.employee)
    .bind(&tenant.marker)
    .fetch_one(&mut *tx)
    .await
    .expect("phone");
    // T-0252 S1: an annual entitlement, held by the employee.
    tenant.leave_entitlement = sqlx::query_scalar(
        "INSERT INTO leave_entitlements (tenant_id, name_ar, name_en, days_per_year, is_default) \
         VALUES ($1, 'استحقاق', $2, 26, true) RETURNING id",
    )
    .bind(id)
    .bind(&tenant.marker)
    .fetch_one(&mut *tx)
    .await
    .expect("leave entitlement");
    sqlx::query(
        "INSERT INTO leave_employee_entitlements (tenant_id, employee_id, entitlement_id, effective_from, \
         days_per_year, source) VALUES ($1, $2, $3, DATE '2026-01-01', 26, 'ASSIGNED')",
    )
    .bind(id)
    .bind(tenant.employee)
    .bind(tenant.leave_entitlement)
    .execute(&mut *tx)
    .await
    .expect("employee leave entitlement");
    // T-0252 S3: the employee's own leave year and one written year end.
    sqlx::query(
        "INSERT INTO leave_employee_balance_years (tenant_id, employee_id, balance_year) VALUES ($1, $2, 'CALENDAR')",
    )
    .bind(id)
    .bind(tenant.employee)
    .execute(&mut *tx)
    .await
    .expect("employee leave year");
    sqlx::query(
        "INSERT INTO leave_year_end_lines (tenant_id, employee_id, leave_type_code, year_end, held_x100, kept_x100, \
         lapsed_x100, rule, cap_days) VALUES ($1, $2, 'annual', DATE '2026-01-01', 3500, 3000, 500, 'CARRY_UP_TO', 30)",
    )
    .bind(id)
    .bind(tenant.employee)
    .execute(&mut *tx)
    .await
    .expect("leave year-end line");
    sqlx::query(
        "INSERT INTO leave_year_end_corrections (tenant_id, employee_id, leave_type_code, year_end, lapsed_x100, \
         reason, corrected_by_membership_id) VALUES ($1, $2, 'annual', DATE '2026-01-01', 0, 'Fixture correction', $3)",
    )
    .bind(id)
    .bind(tenant.employee)
    .bind(tenant.owner_membership)
    .execute(&mut *tx)
    .await
    .expect("leave year-end correction");
    tenant.punch_location_group = sqlx::query_scalar(
        "INSERT INTO time_punch_location_groups (tenant_id, name_ar, name_en) VALUES ($1, 'مجموعة مواقع', $2) \
         RETURNING id",
    )
    .bind(id)
    .bind(&tenant.marker)
    .fetch_one(&mut *tx)
    .await
    .expect("punch location group");
    sqlx::query(
        "INSERT INTO time_punch_location_group_items (tenant_id, group_id, work_location_id, side) \
         VALUES ($1, $2, $3, 'BOTH')",
    )
    .bind(id)
    .bind(tenant.punch_location_group)
    .bind(tenant.work_location)
    .execute(&mut *tx)
    .await
    .expect("punch location group item");
    // T-0264 S1: a draft and its open pre-hire space.
    tenant.employee_draft = sqlx::query_scalar(
        "INSERT INTO employee_drafts (tenant_id, created_by_membership_id) VALUES ($1, $2) RETURNING id",
    )
    .bind(id)
    .bind(tenant.owner_membership)
    .fetch_one(&mut *tx)
    .await
    .expect("employee draft");
    tenant.prehire_space = sqlx::query_scalar(
        "INSERT INTO prehire_spaces (tenant_id, draft_id, sections, created_by_membership_id) \
         VALUES ($1, $2, '{PERSONAL}', $3) RETURNING id",
    )
    .bind(id)
    .bind(tenant.employee_draft)
    .bind(tenant.owner_membership)
    .fetch_one(&mut *tx)
    .await
    .expect("pre-hire space");
    // T-0173 S2: a notice of the owner and a mail of it.
    tenant.notification = sqlx::query_scalar(
        "INSERT INTO notifications (tenant_id, recipient_membership_id, kind, entity_type, entity_id, dedupe_key) \
         VALUES ($1, $2, 'LETTER_READY', 'HR_LETTER', gen_random_uuid(), 'qa-target') RETURNING id",
    )
    .bind(id)
    .bind(tenant.owner_membership)
    .fetch_one(&mut *tx)
    .await
    .expect("notification");
    tenant.email_outbox = sqlx::query_scalar(
        "INSERT INTO email_outbox (tenant_id, membership_id, purpose, notification_id) \
         VALUES ($1, $2, 'NOTICE', $3) RETURNING id",
    )
    .bind(id)
    .bind(tenant.owner_membership)
    .bind(tenant.notification)
    .fetch_one(&mut *tx)
    .await
    .expect("e-mail outbox row");
    // T-0211 S1: a contract with a probation, a history line and an undecided review with an opinion.
    tenant.contract = sqlx::query_scalar(
        "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, probation_end_date, weekly_hours, \
         basic_salary) VALUES ($1, $2, 'INDEFINITE', DATE '2026-01-01', DATE '2026-03-31', 48, 100000) RETURNING id",
    )
    .bind(id)
    .bind(tenant.employee)
    .fetch_one(&mut *tx)
    .await
    .expect("contract");
    tenant.employment_event = sqlx::query_scalar(
        "INSERT INTO employment_events (tenant_id, employee_id, event_type, effective_date) \
         VALUES ($1, $2, 'CONTRACT_CHANGE', DATE '2026-01-01') RETURNING id",
    )
    .bind(id)
    .bind(tenant.employee)
    .fetch_one(&mut *tx)
    .await
    .expect("employment event");
    sqlx::query(
        "INSERT INTO contract_reviews (tenant_id, employee_id, contract_id, subject, stage, due_date, opinion, \
         opinion_note, opinion_by_membership_id, opinion_at) \
         VALUES ($1, $2, $3, 'PROBATION_END', 0, DATE '2026-03-31', 'CONFIRM', $4, $5, now())",
    )
    .bind(id)
    .bind(tenant.employee)
    .bind(tenant.contract)
    .bind(&tenant.marker)
    .bind(tenant.owner_membership)
    .execute(&mut *tx)
    .await
    .expect("contract review");
    // T-0278 S0: his salary changed from a date.
    tenant.contract_pay_change = sqlx::query_scalar(
        "INSERT INTO contract_pay_changes (tenant_id, contract_id, change_no, effective_from, basic_salary, \
         housing_allowance, other_allowances, reason, history_event_id, created_by_membership_id) \
         VALUES ($1, $2, 1, DATE '2026-06-01', 110000, 0, 0, left($3, 300), $4, $5) RETURNING id",
    )
    .bind(id)
    .bind(tenant.contract)
    .bind(&tenant.marker)
    .bind(tenant.employment_event)
    .bind(tenant.owner_membership)
    .fetch_one(&mut *tx)
    .await
    .expect("salary change");
    // T-0244 S7: his salary held on a court order (the release probe closes it).
    tenant.salary_hold = sqlx::query_scalar(
        "INSERT INTO payroll_salary_holds (tenant_id, employee_id, from_month, reason_code, document_reference, share_bp, \
         debt_kind, reason, created_by_membership_id) \
         VALUES ($1, $2, DATE '2026-01-01', 'COURT_ORDER', 'SYN-COURT-1', 2500, 'OTHER', $3, $4) \
         RETURNING id",
    )
    .bind(id)
    .bind(tenant.employee)
    .bind(format!("Synthetic hold {}", tenant.marker))
    .bind(tenant.owner_membership)
    .fetch_one(&mut *tx)
    .await
    .expect("salary hold");
    // T-0244 S4 follow-ups: a queued operation (the payslip file FK probes point at it).
    tenant.async_operation = sqlx::query_scalar(
        "WITH j AS (INSERT INTO jobs (tenant_id, kind, payload, max_attempts) \
         VALUES ($1, 'demo.echo', jsonb_build_object('marker', $2::text), 1) RETURNING tenant_id, id) \
         INSERT INTO async_operations (tenant_id, kind, idempotency_key, subject_id, requested_by_membership_id, job_id) \
         SELECT tenant_id, 'demo.echo', gen_random_uuid(), gen_random_uuid(), $3, id FROM j RETURNING id",
    )
    .bind(id)
    .bind(&tenant.marker)
    .bind(tenant.owner_membership)
    .fetch_one(&mut *tx)
    .await
    .expect("async operation");
    // T-0250 S1: a second pay group of the legal entity.
    tenant.pay_group = sqlx::query_scalar(
        "INSERT INTO payroll_pay_groups (tenant_id, legal_entity_id, name_ar, name_en) \
         VALUES ($1, $2, 'مجموعة تجريبية', $3) RETURNING id",
    )
    .bind(id)
    .bind(tenant.legal_entity)
    .bind(format!("Synthetic group {}", tenant.marker))
    .fetch_one(&mut *tx)
    .await
    .expect("pay group");
    // T-0283: a trip policy and a city; the probes name them, and need one of each in the attacking tenant.
    tenant.trip_policy = sqlx::query_scalar(
        "INSERT INTO payroll_trip_policies (tenant_id, name, name_key) VALUES ($1, left($2, 100), 'fixture') RETURNING id",
    )
    .bind(id)
    .bind(&tenant.marker)
    .fetch_one(&mut *tx)
    .await
    .expect("trip policy");
    // T-0285: an hour policy, as well.
    tenant.hour_policy = sqlx::query_scalar(
        "INSERT INTO payroll_hour_policies (tenant_id, name_ar, name_ar_key, hours) VALUES ($1, left($2, 100), 'fixture', 9) RETURNING id",
    )
    .bind(id)
    .bind(&tenant.marker)
    .fetch_one(&mut *tx)
    .await
    .expect("hour policy");
    tenant.trip_city = sqlx::query_scalar(
        "INSERT INTO payroll_trip_cities (tenant_id, name, name_key) VALUES ($1, left($2, 100), 'fixture') RETURNING id",
    )
    .bind(id)
    .bind(&tenant.marker)
    .fetch_one(&mut *tx)
    .await
    .expect("trip city");
    // T-0270: an approved trip that can be cancelled or taken by a run, then waiting ones for the insert of their days.
    tenant.trip = sqlx::query_scalar(
        "INSERT INTO payroll_trips (tenant_id, employee_id, city_id, first_day, last_day, purpose, accommodation, transport, food, \
         requested_by_membership_id, status, decided_at, terms, amount) \
         VALUES ($1, $2, $3, DATE '2026-04-05', DATE '2026-04-05', left($4, 300), true, true, true, $5, 'APPROVED', now(), \
         jsonb_build_object('policy', jsonb_build_object('id', $6::uuid, 'name', 'fixture'), 'stay_basis', 'PER_DAY', \
         'destination', jsonb_build_object('city_id', $3::uuid, 'city_name', 'fixture', 'travel_days', 0, 'accommodation', 100, \
         'transport', 0, 'food', 0, 'total', 100)), 100) RETURNING id",
    )
    .bind(id)
    .bind(tenant.employee)
    .bind(tenant.trip_city)
    .bind(&tenant.marker)
    .bind(tenant.owner_membership)
    .bind(tenant.trip_policy)
    .fetch_one(&mut *tx)
    .await
    .expect("approved business trip");
    sqlx::query(
        "INSERT INTO payroll_trips (tenant_id, employee_id, city_id, first_day, last_day, purpose, accommodation, transport, food, \
         requested_by_membership_id) SELECT $1, $2, $3, DATE '2026-05-01' + n, DATE '2026-05-01' + n, left($4, 300), true, true, \
         true, $5 FROM generate_series(1, 8) n",
    )
    .bind(id)
    .bind(tenant.employee)
    .bind(tenant.trip_city)
    .bind(&tenant.marker)
    .bind(tenant.owner_membership)
    .execute(&mut *tx)
    .await
    .expect("waiting business trips");
    sqlx::query(
        "INSERT INTO time_trip_days (tenant_id, employee_id, trip_id, first_day, last_day) \
         SELECT tenant_id, employee_id, id, first_day, last_day FROM payroll_trips \
         WHERE tenant_id = $1 AND status = 'PENDING' ORDER BY id LIMIT 1",
    )
    .bind(id)
    .execute(&mut *tx)
    .await
    .expect("days of a business trip");
    // T-0297: an approved ticket request that can be cancelled or taken by a run, and one that waits.
    sqlx::query(
        "INSERT INTO payroll_ticket_requests (tenant_id, employee_id, year, family_members, requested_by_membership_id, status, \
         decided_at, terms, amount) VALUES ($1, $2, 2026, 0, $3, 'APPROVED', now(), \
         jsonb_build_object('nationality', 'SAU', 'cost', 100, 'tickets', 1, 'policy_version', 1), 100), \
         ($1, $2, 2027, 1, $3, 'PENDING', NULL, NULL, NULL)",
    )
    .bind(id)
    .bind(tenant.employee)
    .bind(tenant.owner_membership)
    .execute(&mut *tx)
    .await
    .expect("ticket requests");
    // T-0250 S3: the approvers of that group, as a chain of its own.
    tenant.approval_chain = sqlx::query_scalar(
        "INSERT INTO approval_chains (tenant_id, request_type_id, name, priority, steps, active, bound_to) \
         VALUES ($1, $2, $3, 0, '[{\"actor\": \"ROLE\"}]', false, $4) RETURNING id",
    )
    .bind(id)
    .bind(tenant.approval_request_type)
    .bind(&tenant.marker)
    .bind(tenant.pay_group)
    .fetch_one(&mut *tx)
    .await
    .expect("approval chain of a pay group");
    tx.commit().await.expect("commit approval request");
    tenant
}

async fn insert_tenant(pool: &PgPool, label: &str, marker: &str) -> Uuid {
    let id = Uuid::now_v7();
    sqlx::query("INSERT INTO tenants (id, name_ar, name_en) VALUES ($1, $2, $3)")
        .bind(id)
        .bind(format!("شركة {label}"))
        .bind(marker)
        .execute(pool)
        .await
        .expect("tenant");
    id
}

async fn insert_user(pool: &PgPool, local_part: &str) -> Uuid {
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO users (id, email, password_hash) VALUES ($1, $2, 'argon2-synthetic-hash')",
    )
    .bind(id)
    .bind(format!("{local_part}@example.test"))
    .execute(pool)
    .await
    .expect("user");
    id
}

async fn insert_membership(pool: &PgPool, tenant: &Tenant, user: Uuid, role: Option<&str>) -> Uuid {
    let id = Uuid::now_v7();
    let mut tx = probe::begin(pool, Some(&tenant.id.to_string())).await;
    sqlx::query("INSERT INTO user_memberships (id, tenant_id, user_id) VALUES ($1, $2, $3)")
        .bind(id)
        .bind(tenant.id)
        .bind(user)
        .execute(&mut *tx)
        .await
        .expect("membership");
    if let Some(code) = role {
        let scope = if code == "owner" { "ALL" } else { "SELF" };
        sqlx::query(
            "INSERT INTO membership_roles (id, tenant_id, membership_id, role_code, role_id, scope) \
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(Uuid::now_v7())
        .bind(tenant.id)
        .bind(id)
        .bind(code)
        .bind(tenant.role_ids[code])
        .bind(scope)
        .execute(&mut *tx)
        .await
        .expect("membership role");
    }
    tx.commit().await.expect("commit membership");
    id
}
