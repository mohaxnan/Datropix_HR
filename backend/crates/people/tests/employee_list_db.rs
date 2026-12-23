//! T-0239: the employee list on a real PostgreSQL (TestDb, RLS, real roles): states derived from
//! dates (and their edge days), every new filter, the order and its pages, the count cards, a reader of one unit sees and counts only his people,
//! columns beyond the list need their right, and saved views stay with their owner and their company
//! (private views invisible, another company refused, stale version 409). Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use access::testing::{member, member_with_role, tenant_with_roles};
use access::{
    AccessControl, Caller, DataScope, DefaultRole, Grants, GrantsFuture, Permission, Principal,
    Registry, RoleAccess,
};
use audit::RequestMeta;
use db::TenantTx;
use db::testing::TestDb;
use kernel::{AppError, CivilDate, ErrorCode, PageRequest, TenantContext};
use people::Ctx;
use people::contracts::ContractType;
use people::employee_list::{
    DocumentExpiry, EmployeeColumn, EmployeeListParams, EmployeeSort, EmploymentState,
    ExpiryDocument, PaymentDetails, UserAccount,
};
use people::employee_views::{self, EmployeeViewInput, EmployeeViewSort};
use people::employees::{self, EmployeeFilter, EmployeeSummary};
use people::groups::rules::{GroupRules, NamedMode};
use people::groups::{self, GroupInput, GroupKind, NamedPersonInput};
use uuid::Uuid;

const REGISTRY: Registry = Registry::new(&[access::PERMISSIONS, people::PERMISSIONS]);
static ACCESS: RoleAccess = RoleAccess;

/// `people.employee.read` for the whole company and nothing else (no personal data, no changes).
struct ReadOnly;

impl AccessControl for ReadOnly {
    fn grants<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _principal: &'a Principal,
        permission: Permission,
    ) -> GrantsFuture<'a> {
        let allowed = permission == people::EMPLOYEE_READ;
        Box::pin(async move {
            Ok(if allowed {
                Grants::new([DataScope::All])
            } else {
                Grants::none()
            })
        })
    }
}

/// One company: units company ← warehouse, office; five people whose dates say different things.
struct World {
    db: TestDb,
    tenant: TenantContext,
    hr: Principal,
    warehouse: Uuid,
    /// Hired 2020, past probation, IBAN on file, a mobile: at work.
    old: Uuid,
    /// Hired 5 days ago, on probation, linked to a user: NEW + PROBATION.
    fresh: Uuid,
    /// Inactive, last working day in 10 days: NOTICE.
    leaving: Uuid,
    /// Left in 2024 with a reason: TERMINATED.
    gone: Uuid,
    /// Fixed contract; iqama expiring in 10 days, passport expired 3 days ago.
    papers: Uuid,
}

const TODAY: &str = "(now() AT TIME ZONE 'Asia/Riyadh')::date";

impl World {
    async fn new() -> World {
        let db = TestDb::create().await;
        let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
        let hr = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
        let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
        let t = *tenant.tenant_id.as_uuid();
        let entity: Uuid = sqlx::query_scalar(
            "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', 'Entity') RETURNING id",
        )
        .bind(t)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        let unit = |name: &'static str, parent: Option<Uuid>| {
            sqlx::query_scalar::<_, Uuid>(
                "INSERT INTO org_units (tenant_id, name_ar, name_en, parent_id) VALUES ($1, 'وحدة', $2, $3) RETURNING id",
            )
            .bind(t)
            .bind(name)
            .bind(parent)
        };
        let company = unit("Company", None).fetch_one(&mut *tx).await.unwrap();
        let warehouse = unit("Warehouse", Some(company))
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        let office = unit("Office", Some(company))
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let w = World {
            db,
            tenant,
            hr,
            warehouse,
            old: Uuid::nil(),
            fresh: Uuid::nil(),
            leaving: Uuid::nil(),
            gone: Uuid::nil(),
            papers: Uuid::nil(),
        };
        let old = w
            .person(
                "OLD",
                entity,
                warehouse,
                "DATE '2020-01-01'",
                "ACTIVE",
                "NULL",
            )
            .await;
        let fresh = w
            .person(
                "FRESH",
                entity,
                warehouse,
                // Audited: the date expressions are constants of this file, never input.
                &format!("{TODAY} - 5"),
                "ACTIVE",
                "NULL",
            )
            .await;
        let leaving = w
            .person(
                "LEAVING",
                entity,
                office,
                "DATE '2021-01-01'",
                "INACTIVE",
                // Audited: the date expressions are constants of this file, never input.
                &format!("{TODAY} + 10"),
            )
            .await;
        let gone = w
            .person(
                "GONE",
                entity,
                office,
                "DATE '2019-01-01'",
                "INACTIVE",
                "DATE '2024-01-01'",
            )
            .await;
        let papers = w
            .person(
                "PAPERS",
                entity,
                office,
                "DATE '2022-01-01'",
                "ACTIVE",
                "NULL",
            )
            .await;
        w.sql(
            "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, probation_end_date, \
               weekly_hours, basic_salary) VALUES ($1, $2, 'INDEFINITE', DATE '2020-01-01', DATE '2020-03-31', 48, 500000)",
            old,
        )
        .await;
        w.sql(
            "UPDATE employees SET mobile = '0500000001', iban_enc = decode(repeat('ab', 40), 'hex'), \
               iban_bidx = decode(repeat('cd', 32), 'hex') WHERE tenant_id = $1 AND id = $2",
            old,
        )
        .await;
        w.sql(
            // Audited: the date expressions are constants of this file, never input.
            &format!(
                "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, probation_end_date, \
                   weekly_hours, basic_salary) VALUES ($1, $2, 'INDEFINITE', {TODAY} - 5, {TODAY} + 80, 48, 500000)"
            ),
            fresh,
        )
        .await;
        w.sql(
            // Audited: the date expressions are constants of this file, never input.
            &format!(
                "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, end_date, \
                   weekly_hours, basic_salary) VALUES ($1, $2, 'FIXED', DATE '2022-01-01', {TODAY} + 200, 48, 500000)"
            ),
            papers,
        )
        .await;
        w.sql(
            // Audited: the date expressions are constants of this file, never input.
            &format!(
                "INSERT INTO identity_documents (tenant_id, employee_id, document_type, expiry_date) \
                 VALUES ($1, $2, 'IQAMA', {TODAY} + 10), ($1, $2, 'PASSPORT', {TODAY} - 3)"
            ),
            papers,
        )
        .await;
        w.sql(
            "INSERT INTO employment_events (tenant_id, employee_id, event_type, effective_date, changes) \
             VALUES ($1, $2, 'TERMINATION', DATE '2024-01-01', '[{\"field\": \"reason\", \"before\": null, \"after\": \"Moved abroad\"}]')",
            gone,
        )
        .await;
        let user = member_with_role(
            w.db.migrator(),
            w.db.app_user(),
            tenant,
            DefaultRole::Employee,
        )
        .await;
        let mut tx = w.db.app_user().begin_tenant(&tenant).await.unwrap();
        people::directory::seed_user_link(&mut tx, fresh, user.membership_id)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        World {
            old,
            fresh,
            leaving,
            gone,
            papers,
            ..w
        }
    }

    async fn person(
        &self,
        code: &str,
        entity: Uuid,
        unit: Uuid,
        hired: &str,
        status: &str,
        end: &str,
    ) -> Uuid {
        // Audited: the date expressions are constants of this file, never input.
        let statement = format!(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
               family_name_en, nationality, gender, hire_date, legal_entity_id, org_unit_id, status, end_date) \
             VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', $2, 'SAU', 'MALE', {hired}, $3, $4, $5, {end}) RETURNING id"
        );
        let mut tx = self.db.app_user().begin_tenant(&self.tenant).await.unwrap();
        // Audited: `statement` above is built from this file's constant date expressions only.
        let id = sqlx::query_scalar(sqlx::AssertSqlSafe(statement))
            .bind(self.tenant.tenant_id.as_uuid())
            .bind(code)
            .bind(entity)
            .bind(unit)
            .bind(status)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        id
    }

    async fn sql(&self, statement: &str, employee: Uuid) {
        let mut tx = self.db.app_user().begin_tenant(&self.tenant).await.unwrap();
        // Audited: the statements are constants of this file, never input.
        sqlx::query(sqlx::AssertSqlSafe(statement.to_owned()))
            .bind(self.tenant.tenant_id.as_uuid())
            .bind(employee)
            .execute(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    async fn list_as(
        &self,
        access: &'static dyn AccessControl,
        who: Principal,
        filter: &EmployeeFilter,
    ) -> Result<(Vec<EmployeeSummary>, bool), AppError> {
        let caller = Caller {
            principal: who,
            access,
        };
        let c = ctx(&self.db, &caller);
        let page = PageRequest::new(Some(200), None).unwrap();
        employees::list(&c, filter, &page)
            .await
            .map(|page| (page.items, page.limited))
    }

    async fn codes(&self, filter: EmployeeFilter) -> Vec<String> {
        let (items, _) = self.list_as(&ACCESS, self.hr, &filter).await.unwrap();
        items.into_iter().map(|item| item.employee_code).collect()
    }
}

fn ctx<'a>(db: &'a TestDb, caller: &'a Caller<'a>) -> Ctx<'a> {
    Ctx {
        database: db.app_user(),
        keyring: None,
        caller,
    }
}

fn caller(principal: Principal) -> Caller<'static> {
    Caller {
        principal,
        access: &ACCESS,
    }
}

fn day_in(days: i64) -> CivilDate {
    // The tests run near the Riyadh date; a filter around it is checked with a wide margin.
    CivilDate::from_naive(chrono::Utc::now().date_naive() + chrono::Duration::days(days))
}

#[tokio::test]
async fn states_come_from_the_dates_and_filter_the_list() {
    let w = World::new().await;
    let (items, limited) = w
        .list_as(&ACCESS, w.hr, &EmployeeFilter::default())
        .await
        .unwrap();
    assert!(!limited);
    let states = |id: Uuid| {
        items
            .iter()
            .find(|item| item.id == id)
            .unwrap()
            .employment_states
            .clone()
    };
    use EmploymentState::{Active, New, Notice, Probation, Terminated};
    assert_eq!(states(w.old), [Active]);
    assert_eq!(states(w.fresh), [Active, New, Probation]);
    assert_eq!(states(w.leaving), [Active, Notice]);
    assert_eq!(states(w.gone), [Terminated]);
    assert_eq!(states(w.papers), [Active]);
    let papers = items.iter().find(|item| item.id == w.papers).unwrap();
    assert!(papers.id_expiry_date.is_some() && papers.passport_expiry_date.is_some());
    let old = items.iter().find(|item| item.id == w.old).unwrap();
    assert!(old.has_iban && !old.has_user_account);
    // Asked-for columns only: the mobile stays empty unless MOBILE is asked for.
    assert_eq!(old.mobile, None);

    for (state, expected) in [
        (EmploymentState::New, vec!["FRESH"]),
        (EmploymentState::Probation, vec!["FRESH"]),
        (EmploymentState::Notice, vec!["LEAVING"]),
        (EmploymentState::Terminated, vec!["GONE"]),
        (
            EmploymentState::Active,
            vec!["FRESH", "LEAVING", "OLD", "PAPERS"],
        ),
    ] {
        let found = w
            .codes(EmployeeFilter {
                employment_state: Some(state),
                ..EmployeeFilter::default()
            })
            .await;
        assert_eq!(found, expected, "{state:?}");
    }
}

#[tokio::test]
async fn every_new_filter_finds_its_people() {
    let w = World::new().await;
    let by = |filter: EmployeeFilter| w.codes(filter);
    let none = EmployeeFilter::default;
    assert_eq!(
        by(EmployeeFilter {
            document_expiry: Some(DocumentExpiry::Expiring),
            ..none()
        })
        .await,
        ["PAPERS"]
    );
    assert_eq!(
        by(EmployeeFilter {
            document_expiry: Some(DocumentExpiry::Expired),
            expiry_document: Some(ExpiryDocument::Passport),
            ..none()
        })
        .await,
        ["PAPERS"]
    );
    assert!(
        by(EmployeeFilter {
            document_expiry: Some(DocumentExpiry::Expiring),
            expiry_document: Some(ExpiryDocument::Passport),
            ..none()
        })
        .await
        .is_empty()
    );
    // The contract ends in 200 days: inside a 365-day window only.
    assert!(
        by(EmployeeFilter {
            document_expiry: Some(DocumentExpiry::Expiring),
            expiry_document: Some(ExpiryDocument::Contract),
            ..none()
        })
        .await
        .is_empty()
    );
    assert_eq!(
        by(EmployeeFilter {
            document_expiry: Some(DocumentExpiry::ExpiredOrExpiring),
            expiry_document: Some(ExpiryDocument::Contract),
            expiry_within_days: Some(365),
            ..none()
        })
        .await,
        ["PAPERS"]
    );
    assert_eq!(
        by(EmployeeFilter {
            payment_details: Some(PaymentDetails::Present),
            ..none()
        })
        .await,
        ["OLD"]
    );
    assert_eq!(
        by(EmployeeFilter {
            payment_details: Some(PaymentDetails::Missing),
            ..none()
        })
        .await
        .len(),
        4
    );
    assert_eq!(
        by(EmployeeFilter {
            contract_type: Some(ContractType::Fixed),
            ..none()
        })
        .await,
        ["PAPERS"]
    );
    assert_eq!(
        by(EmployeeFilter {
            hire_date_from: Some(day_in(-30)),
            ..none()
        })
        .await,
        ["FRESH"]
    );
    assert_eq!(
        by(EmployeeFilter {
            hire_date_to: Some(CivilDate::from_naive(
                chrono::NaiveDate::from_ymd_opt(2019, 12, 31).unwrap()
            )),
            ..none()
        })
        .await,
        ["GONE"]
    );
    assert_eq!(
        by(EmployeeFilter {
            user_account: Some(UserAccount::Linked),
            ..none()
        })
        .await,
        ["FRESH"]
    );
    assert_eq!(
        by(EmployeeFilter {
            user_account: Some(UserAccount::None),
            ..none()
        })
        .await,
        ["GONE", "LEAVING", "OLD", "PAPERS"]
    );

    // Members of a group today (a STATIC group naming two people).
    let hr = caller(w.hr);
    let group = groups::create(
        &ctx(&w.db, &hr),
        &RequestMeta::default(),
        &GroupInput {
            name_ar: "مجموعة".into(),
            name_en: "Two people".into(),
            description: None,
            kind: GroupKind::Static,
            rules: GroupRules::default(),
            people: vec![
                NamedPersonInput {
                    employee_id: w.fresh,
                    mode: NamedMode::Include,
                },
                NamedPersonInput {
                    employee_id: w.papers,
                    mode: NamedMode::Include,
                },
            ],
            manager_employee_id: None,
            extra_manager_ids: Vec::new(),
        },
    )
    .await
    .unwrap();
    assert_eq!(
        by(EmployeeFilter {
            group_id: Some(group.id),
            ..none()
        })
        .await,
        ["FRESH", "PAPERS"]
    );
    let unknown = w
        .list_as(
            &ACCESS,
            w.hr,
            &EmployeeFilter {
                group_id: Some(Uuid::now_v7()),
                ..none()
            },
        )
        .await
        .unwrap_err();
    assert_eq!(unknown.details[0].field, "group_id");

    // Filters that cannot be.
    for (filter, field) in [
        (
            EmployeeFilter {
                expiry_within_days: Some(0),
                ..none()
            },
            "expiry_within_days",
        ),
        (
            EmployeeFilter {
                expiry_document: Some(ExpiryDocument::Id),
                ..none()
            },
            "document_expiry",
        ),
        (
            EmployeeFilter {
                hire_date_from: Some(day_in(1)),
                hire_date_to: Some(day_in(-1)),
                ..none()
            },
            "hire_date_from",
        ),
    ] {
        let error = w.list_as(&ACCESS, w.hr, &filter).await.unwrap_err();
        assert_eq!(error.code, ErrorCode::ValidationFailed, "{field}");
        assert_eq!(error.details[0].field, field);
    }
}

#[tokio::test]
async fn counts_and_rows_stay_within_the_readers_reach() {
    let w = World::new().await;
    let hr = caller(w.hr);
    let all = employees::counts(&ctx(&w.db, &hr), &EmployeeFilter::default())
        .await
        .unwrap();
    assert!(!all.limited);
    assert_eq!(
        (
            all.all,
            all.active,
            all.new,
            all.probation,
            all.notice,
            all.terminated,
            all.documents,
            all.without_user_account
        ),
        (5, 4, 1, 1, 1, 1, 1, 3)
    );
    // Each card counts what its quick filter lists.
    for (state, counted) in [
        (EmploymentState::Active, all.active),
        (EmploymentState::New, all.new),
        (EmploymentState::Probation, all.probation),
        (EmploymentState::Notice, all.notice),
        (EmploymentState::Terminated, all.terminated),
    ] {
        let listed = w
            .codes(EmployeeFilter {
                employment_state: Some(state),
                ..EmployeeFilter::default()
            })
            .await;
        assert_eq!(i64::try_from(listed.len()).unwrap(), counted, "{state:?}");
    }

    let officer = member(
        w.db.migrator(),
        w.db.app_user(),
        w.tenant,
        &[("hr_officer", DataScope::OrgUnit(w.warehouse))],
    )
    .await;
    let (items, limited) = w
        .list_as(&ACCESS, officer, &EmployeeFilter::default())
        .await
        .unwrap();
    assert!(limited);
    let mut codes: Vec<&str> = items
        .iter()
        .map(|item| item.employee_code.as_str())
        .collect();
    codes.sort_unstable();
    assert_eq!(codes, ["FRESH", "OLD"]);
    let unit = caller(officer);
    let counted = employees::counts(&ctx(&w.db, &unit), &EmployeeFilter::default())
        .await
        .unwrap();
    assert!(counted.limited);
    assert_eq!(
        (
            counted.all,
            counted.active,
            counted.new,
            counted.notice,
            counted.terminated,
            counted.documents
        ),
        (2, 2, 1, 0, 0, 0)
    );
    // Identity numbers and the reason of leaving are for a company-wide reader only.
    for column in [
        EmployeeColumn::IdNumber,
        EmployeeColumn::PassportNumber,
        EmployeeColumn::LeavingReason,
    ] {
        let error = w
            .list_as(
                &ACCESS,
                officer,
                &EmployeeFilter {
                    columns: vec![column],
                    ..EmployeeFilter::default()
                },
            )
            .await
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::Forbidden, "{column:?}");
        assert_eq!(
            error.details[0].field,
            format!("columns.{}", column.code()),
            "the refusal names the column"
        );
    }

    // Without the read right: refused, nothing counted.
    let nobody = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        w.tenant,
        DefaultRole::Employee,
    )
    .await;
    let refused = caller(nobody);
    assert_eq!(
        employees::counts(&ctx(&w.db, &refused), &EmployeeFilter::default())
            .await
            .unwrap_err()
            .code,
        ErrorCode::Forbidden
    );
}

#[tokio::test]
async fn personal_columns_need_the_personal_right_and_are_audited() {
    static READ_ONLY: ReadOnly = ReadOnly;
    let w = World::new().await;
    let personal = EmployeeFilter {
        columns: vec![EmployeeColumn::Mobile, EmployeeColumn::BirthDate],
        ..EmployeeFilter::default()
    };
    let error = w.list_as(&READ_ONLY, w.hr, &personal).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    // The same reader without personal columns: the list itself.
    assert_eq!(
        w.list_as(&READ_ONLY, w.hr, &EmployeeFilter::default())
            .await
            .unwrap()
            .0
            .len(),
        5
    );

    let (items, _) = w.list_as(&ACCESS, w.hr, &personal).await.unwrap();
    let old = items.iter().find(|item| item.id == w.old).unwrap();
    assert_eq!(old.mobile.as_deref(), Some("0500000001"));
    let reason = EmployeeFilter {
        columns: vec![EmployeeColumn::LeavingReason],
        ..EmployeeFilter::default()
    };
    let (items, _) = w.list_as(&ACCESS, w.hr, &reason).await.unwrap();
    let gone = items.iter().find(|item| item.id == w.gone).unwrap();
    assert_eq!(gone.leaving_reason.as_deref(), Some("Moved abroad"));

    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let audited: Vec<String> = sqlx::query_scalar(
        "SELECT after_data::text FROM audit_events \
         WHERE tenant_id = $1 AND action = 'people.personal.list_view' ORDER BY occurred_at, id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(audited.len(), 2);
    assert!(audited[0].contains("MOBILE") && audited[0].contains("BIRTH_DATE"));
    assert!(!audited[0].contains("0500000001"));
}

fn view(name: &str, shared: bool) -> EmployeeViewInput {
    EmployeeViewInput {
        name: name.into(),
        shared,
        columns: vec!["EMPLOYEE_CODE".into(), "EMPLOYMENT_STATES".into()],
        filters: EmployeeListParams {
            employment_state: Some(EmploymentState::Probation),
            ..EmployeeListParams::default()
        },
        sort: Some(EmployeeViewSort {
            column: "HIRE_DATE".into(),
            descending: true,
        }),
    }
}

#[tokio::test]
async fn saved_views_stay_with_their_owner_and_company() {
    static READ_ONLY: ReadOnly = ReadOnly;
    let w = World::new().await;
    let meta = RequestMeta::default();
    let hr = caller(w.hr);
    let mine = employee_views::create(&ctx(&w.db, &hr), &meta, &view("Probation", false))
        .await
        .unwrap();
    assert!(mine.mine && !mine.shared && mine.version == 1);
    assert_eq!(
        mine.filters.employment_state,
        Some(EmploymentState::Probation)
    );

    // Another HR person of the same company: the private view does not exist for him.
    let colleague = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        w.tenant,
        DefaultRole::HrAdmin,
    )
    .await;
    let other = caller(colleague);
    assert!(
        employee_views::list(&ctx(&w.db, &other))
            .await
            .unwrap()
            .items
            .is_empty()
    );
    let hidden = employee_views::update(
        &ctx(&w.db, &other),
        &meta,
        mine.id,
        1,
        &view("Mine now", false),
    )
    .await
    .unwrap_err();
    assert_eq!(hidden.code, ErrorCode::NotFound);

    // Shared: he sees it, read-only.
    let shared = employee_views::update(
        &ctx(&w.db, &hr),
        &meta,
        mine.id,
        1,
        &view("Probation", true),
    )
    .await
    .unwrap();
    assert_eq!(shared.version, 2);
    let seen = employee_views::list(&ctx(&w.db, &other))
        .await
        .unwrap()
        .items;
    assert_eq!(seen.len(), 1);
    assert!(!seen[0].mine);
    let refused = employee_views::delete(&ctx(&w.db, &other), &meta, mine.id, 2)
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::Forbidden);

    // A stale version changes nothing.
    let stale = employee_views::update(&ctx(&w.db, &hr), &meta, mine.id, 1, &view("Old", true))
        .await
        .unwrap_err();
    assert_eq!(stale.code, ErrorCode::Conflict);
    assert_eq!(stale.details[0].code, "STALE_VERSION");

    // Another company: nothing to see, nothing to change.
    let elsewhere = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        elsewhere,
        DefaultRole::HrAdmin,
    )
    .await;
    let stranger = caller(stranger);
    assert!(
        employee_views::list(&ctx(&w.db, &stranger))
            .await
            .unwrap()
            .items
            .is_empty()
    );
    assert_eq!(
        employee_views::delete(&ctx(&w.db, &stranger), &meta, mine.id, 2)
            .await
            .unwrap_err()
            .code,
        ErrorCode::NotFound
    );

    // Sharing needs the right to change the company's people configuration.
    let reader = Caller {
        principal: colleague,
        access: &READ_ONLY,
    };
    assert_eq!(
        employee_views::create(&ctx(&w.db, &reader), &meta, &view("Shared", true))
            .await
            .unwrap_err()
            .code,
        ErrorCode::Forbidden
    );
    employee_views::create(&ctx(&w.db, &reader), &meta, &view("Private", false))
        .await
        .unwrap();

    // What a view may hold: never a search, only known columns, filters the list accepts.
    let mut searched = view("Searched", false);
    searched.filters.q = Some("1000000001".into());
    let mut unknown_column = view("Columns", false);
    unknown_column.columns.push("BASIC_SALARY".into());
    let mut bad_filter = view("Window", false);
    bad_filter.filters.expiry_within_days = Some(999);
    for (input, field) in [
        (searched, "filters.q"),
        (unknown_column, "columns"),
        (bad_filter, "filters.expiry_within_days"),
    ] {
        let error = employee_views::create(&ctx(&w.db, &hr), &meta, &input)
            .await
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::ValidationFailed, "{field}");
        assert_eq!(error.details[0].field, field);
    }
    let duplicate = employee_views::create(&ctx(&w.db, &hr), &meta, &view("probation ", false))
        .await
        .unwrap_err();
    assert_eq!(duplicate.code, ErrorCode::Conflict);

    // The owner deletes it with the version he saw.
    employee_views::delete(&ctx(&w.db, &hr), &meta, mine.id, 2)
        .await
        .unwrap();
    // The colleague keeps only his own private view; the deleted shared one is gone.
    let left = employee_views::list(&ctx(&w.db, &other))
        .await
        .unwrap()
        .items;
    assert!(left.iter().all(|seen| seen.id != mine.id));
    assert_eq!(left.len(), 1);
    assert!(left[0].mine && left[0].name == "Private");
}

#[tokio::test]
async fn states_hold_on_their_edge_days() {
    let w = World::new().await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let (entity, unit): (Uuid, Uuid) = sqlx::query_as(
        "SELECT legal_entity_id, org_unit_id FROM employees WHERE tenant_id = $1 AND id = $2",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.old)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let hired_today = w.person("D00", entity, unit, TODAY, "ACTIVE", "NULL").await;
    let day_30 = w
        .person(
            "D29",
            entity,
            unit,
            // Audited: the date expressions are constants of this file, never input.
            &format!("{TODAY} - 29"),
            "ACTIVE",
            "NULL",
        )
        .await;
    let day_31 = w
        .person(
            "D30",
            entity,
            unit,
            // Audited: the date expressions are constants of this file, never input.
            &format!("{TODAY} - 30"),
            "ACTIVE",
            "NULL",
        )
        .await;
    let starts_later = w
        .person(
            "LATER",
            entity,
            unit,
            // Audited: the date expressions are constants of this file, never input.
            &format!("{TODAY} + 10"),
            "ACTIVE",
            "NULL",
        )
        .await;
    let probation_ends_today = w
        .person("PEND", entity, unit, "DATE '2023-01-01'", "ACTIVE", "NULL")
        .await;
    w.sql(
        // Audited: the date expressions are constants of this file, never input.
        &format!(
            "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, probation_end_date, \
               weekly_hours, basic_salary) VALUES ($1, $2, 'INDEFINITE', DATE '2023-01-01', {TODAY}, 48, 500000)"
        ),
        probation_ends_today,
    )
    .await;
    let probation_ended = w
        .person("PDONE", entity, unit, "DATE '2023-01-01'", "ACTIVE", "NULL")
        .await;
    w.sql(
        // Audited: the date expressions are constants of this file, never input.
        &format!(
            "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, probation_end_date, \
               weekly_hours, basic_salary) VALUES ($1, $2, 'INDEFINITE', DATE '2023-01-01', {TODAY} - 1, 48, 500000)"
        ),
        probation_ended,
    )
    .await;
    let last_day_today = w
        .person(
            "LASTDAY",
            entity,
            unit,
            "DATE '2023-01-01'",
            "INACTIVE",
            TODAY,
        )
        .await;
    let left_yesterday = w
        .person(
            "YDAY",
            entity,
            unit,
            "DATE '2023-01-01'",
            "INACTIVE",
            // Audited: the date expressions are constants of this file, never input.
            &format!("{TODAY} - 1"),
        )
        .await;

    let (items, _) = w
        .list_as(&ACCESS, w.hr, &EmployeeFilter::default())
        .await
        .unwrap();
    let states = |id: Uuid| {
        items
            .iter()
            .find(|item| item.id == id)
            .unwrap()
            .employment_states
            .clone()
    };
    use EmploymentState::{Active, New, Notice, Probation, Terminated};
    assert_eq!(states(hired_today), [Active, New], "hired today");
    assert_eq!(states(day_30), [Active, New], "the 30th day");
    assert_eq!(states(day_31), [Active], "the 31st day");
    // Hired on a later day: at work on the books, not yet NEW.
    assert_eq!(states(starts_later), [Active], "starts later");
    assert_eq!(states(probation_ends_today), [Active, Probation]);
    assert_eq!(states(probation_ended), [Active]);
    assert_eq!(states(last_day_today), [Active, Notice], "last day today");
    assert_eq!(states(left_yesterday), [Terminated], "left yesterday");
}

#[tokio::test]
async fn the_list_sorts_by_a_column_and_pages_in_that_order() {
    let w = World::new().await;
    let hr = caller(w.hr);
    let c = ctx(&w.db, &hr);
    let sorted = |code: &str, descending: bool| EmployeeFilter {
        sort: EmployeeSort::parse("sort", Some(code), descending).unwrap(),
        ..EmployeeFilter::default()
    };
    let mut cursor: Option<String> = None;
    let mut seen = Vec::new();
    let by_hire = sorted("HIRE_DATE", true);
    loop {
        let page = PageRequest::new(Some(2), cursor.clone()).unwrap();
        let found = employees::list(&c, &by_hire, &page).await.unwrap();
        seen.extend(found.items.into_iter().map(|item| item.employee_code));
        match found.page.next_cursor() {
            Some(next) => cursor = Some(next.to_owned()),
            None => break,
        }
    }
    assert_eq!(seen, ["FRESH", "PAPERS", "LEAVING", "OLD", "GONE"]);

    // Empty values last, ties by employee code.
    assert_eq!(
        w.codes(sorted("PROBATION_END", false)).await,
        ["OLD", "FRESH", "GONE", "LEAVING", "PAPERS"]
    );
    assert_eq!(
        w.codes(sorted("NAME_AR", true)).await,
        ["FRESH", "GONE", "LEAVING", "OLD", "PAPERS"]
    );
    assert_eq!(
        w.codes(sorted("EMPLOYEE_CODE", true)).await,
        ["PAPERS", "OLD", "LEAVING", "GONE", "FRESH"]
    );

    // A cursor of one order is refused by another.
    let first = employees::list(&c, &by_hire, &PageRequest::new(Some(2), None).unwrap())
        .await
        .unwrap();
    let next = first.page.next_cursor().unwrap().to_owned();
    let page = PageRequest::new(Some(2), Some(next)).unwrap();
    let error = employees::list(&c, &EmployeeFilter::default(), &page)
        .await
        .unwrap_err();
    assert_eq!(error.details[0].field, "cursor");
}

#[tokio::test]
async fn saved_views_are_held_apart_by_the_database_itself() {
    let w = World::new().await;
    let hr = caller(w.hr);
    let mine = employee_views::create(
        &ctx(&w.db, &hr),
        &RequestMeta::default(),
        &view("Mine", true),
    )
    .await
    .unwrap();
    let elsewhere = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        elsewhere,
        DefaultRole::HrAdmin,
    )
    .await;
    for database in [w.db.app_user(), w.db.app_worker()] {
        let mut tx = database.begin_tenant(&elsewhere).await.unwrap();
        // Another company's rows do not exist, even shared ones and even by id.
        let seen: i64 =
            sqlx::query_scalar("SELECT count(*) FROM employee_list_views WHERE id = $1")
                .bind(mine.id)
                .fetch_one(&mut *tx)
                .await
                .unwrap();
        assert_eq!(seen, 0);
        let changed = sqlx::query("UPDATE employee_list_views SET name = 'taken' WHERE id = $1")
            .bind(mine.id)
            .execute(&mut *tx)
            .await
            .unwrap();
        assert_eq!(changed.rows_affected(), 0);
        tx.commit().await.unwrap();
        // A row written for another company is refused (RLS WITH CHECK).
        let mut tx = database.begin_tenant(&elsewhere).await.unwrap();
        let refused = sqlx::query(
            "INSERT INTO employee_list_views (tenant_id, owner_membership_id, name) VALUES ($1, $2, 'x')",
        )
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(w.hr.membership_id)
        .execute(&mut *tx)
        .await;
        assert!(refused.is_err());
        drop(tx);
        // A view of this company for a member of the other one is refused (composite FK).
        let mut tx = database.begin_tenant(&elsewhere).await.unwrap();
        let refused = sqlx::query(
            "INSERT INTO employee_list_views (tenant_id, owner_membership_id, name) VALUES ($1, $2, 'x')",
        )
        .bind(elsewhere.tenant_id.as_uuid())
        .bind(w.hr.membership_id)
        .execute(&mut *tx)
        .await;
        assert!(refused.is_err());
        drop(tx);
    }
    // The search text is refused by the table too, not only by the api.
    let mut tx = w.db.app_user().begin_tenant(&elsewhere).await.unwrap();
    let refused = sqlx::query(
        "INSERT INTO employee_list_views (tenant_id, owner_membership_id, name, filters) \
         VALUES ($1, $2, 'x', '{\"q\": \"1000000001\"}'::jsonb)",
    )
    .bind(elsewhere.tenant_id.as_uuid())
    .bind(stranger.membership_id)
    .execute(&mut *tx)
    .await;
    assert!(refused.is_err());
}
