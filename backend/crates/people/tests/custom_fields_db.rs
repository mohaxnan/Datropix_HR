//! T-0238: the company's own employee fields on a real PostgreSQL (TestDb, RLS, real roles). The type is
//! locked, a held choice stays, PERSONAL values follow the personal-data right everywhere (file, list
//! columns, list filters), another company sees nothing, the list filters by values, and a field with
//! values is archived, never deleted. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use access::testing::{member_with_role, tenant_with_roles};
use access::{
    AccessControl, Caller, DataScope, DefaultRole, Grants, GrantsFuture, Permission, Principal,
    Registry, RoleAccess,
};
use audit::RequestMeta;
use db::TenantTx;
use db::testing::TestDb;
use kernel::{AppError, CivilDate, ErrorCode, PageRequest, TenantContext};
use people::Ctx;
use people::custom_fields::{
    self, CustomField, CustomFieldCategory, CustomFieldCondition, CustomFieldInput,
    CustomFieldOptionInput, CustomFieldRemoval, CustomFieldTest, CustomFieldType,
    CustomFieldUpdate, CustomFieldValue, CustomFieldValueInput, CustomFieldValuesInput, ListQuery,
};
use people::employees::{self, EmployeeFilter};
use uuid::Uuid;

const REGISTRY: Registry = Registry::new(&[access::PERMISSIONS, people::PERMISSIONS]);
static ACCESS: RoleAccess = RoleAccess;

/// The rights of the employee file without the right on personal data.
struct FileOnly;

impl AccessControl for FileOnly {
    fn grants<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _principal: &'a Principal,
        permission: Permission,
    ) -> GrantsFuture<'a> {
        let allowed = permission == people::EMPLOYEE_READ || permission == people::EMPLOYEE_WRITE;
        Box::pin(async move {
            Ok(if allowed {
                Grants::new([DataScope::All])
            } else {
                Grants::none()
            })
        })
    }
}

struct Company {
    tenant: TenantContext,
    hr: Principal,
    legal_entity: Uuid,
}

impl Company {
    async fn new(db: &TestDb) -> Company {
        let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
        let hr = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
        let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
        let legal_entity = sqlx::query_scalar(
            "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', 'Entity') RETURNING id",
        )
        .bind(tenant.tenant_id.as_uuid())
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
        Company {
            tenant,
            hr,
            legal_entity,
        }
    }

    async fn employee(&self, db: &TestDb, code: &str) -> Uuid {
        let mut tx = db.app_user().begin_tenant(&self.tenant).await.unwrap();
        let id = sqlx::query_scalar(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
               family_name_en, nationality, gender, hire_date, legal_entity_id) \
             VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', DATE '2025-01-01', $3) \
             RETURNING id",
        )
        .bind(self.tenant.tenant_id.as_uuid())
        .bind(code)
        .bind(self.legal_entity)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
        id
    }

    /// (action, before + after) of the audit rows whose action starts with `prefix`, in order.
    async fn audit(&self, db: &TestDb, prefix: &str) -> Vec<(String, String)> {
        let mut tx = db.app_user().begin_tenant(&self.tenant).await.unwrap();
        sqlx::query_as(
            "SELECT action, concat(before_data, after_data) FROM audit_events \
             WHERE tenant_id = $1 AND starts_with(action, $2) ORDER BY occurred_at, id",
        )
        .bind(self.tenant.tenant_id.as_uuid())
        .bind(prefix)
        .fetch_all(&mut *tx)
        .await
        .unwrap()
    }

    async fn stored_values(&self, db: &TestDb, field: Uuid) -> i64 {
        let mut tx = db.app_user().begin_tenant(&self.tenant).await.unwrap();
        sqlx::query_scalar(
            "SELECT count(*) FROM employee_field_values WHERE tenant_id = $1 AND field_id = $2",
        )
        .bind(self.tenant.tenant_id.as_uuid())
        .bind(field)
        .fetch_one(&mut *tx)
        .await
        .unwrap()
    }
}

fn meta() -> RequestMeta {
    RequestMeta {
        request_id: Some(Uuid::now_v7()),
        ip: None,
    }
}

/// `$ctx` = the services' context of `$principal` with the rights of `$access`.
macro_rules! context {
    ($ctx:ident, $db:expr, $principal:expr, $access:expr) => {
        let caller = Caller {
            principal: $principal,
            access: $access,
        };
        let $ctx = Ctx {
            database: $db.app_user(),
            keyring: None,
            caller: &caller,
        };
    };
}

fn option(label: &str) -> CustomFieldOptionInput {
    CustomFieldOptionInput {
        id: None,
        label_ar: format!("خيار {label}"),
        label_en: label.to_owned(),
    }
}

fn kept(field: &CustomField, label: &str) -> CustomFieldOptionInput {
    let found = field
        .options
        .iter()
        .find(|option| option.label_en == label)
        .unwrap();
    CustomFieldOptionInput {
        id: Some(found.id.clone()),
        label_ar: found.label_ar.clone(),
        label_en: found.label_en.clone(),
    }
}

fn option_id(field: &CustomField, label: &str) -> String {
    kept(field, label).id.unwrap()
}

fn input(
    field_type: CustomFieldType,
    category: CustomFieldCategory,
    label: &str,
    options: Vec<CustomFieldOptionInput>,
) -> CustomFieldInput {
    CustomFieldInput {
        field_type,
        category,
        label_ar: format!("حقل {label}"),
        label_en: label.to_owned(),
        required: false,
        position: None,
        options,
    }
}

fn update_of(field: &CustomField, options: Vec<CustomFieldOptionInput>) -> CustomFieldUpdate {
    CustomFieldUpdate {
        field_type: field.field_type,
        category: field.category,
        label_ar: field.label_ar.clone(),
        label_en: field.label_en.clone(),
        required: field.required,
        position: field.position,
        options,
        expected_version: field.version,
    }
}

fn set(field: Uuid, value: CustomFieldValue) -> CustomFieldValuesInput {
    CustomFieldValuesInput {
        values: vec![CustomFieldValueInput {
            field_id: field,
            value: Some(value),
            expected_version: None,
        }],
    }
}

fn text(value: &str) -> CustomFieldValue {
    CustomFieldValue {
        text: Some(value.to_owned()),
        ..Default::default()
    }
}

fn number(value: &str) -> CustomFieldValue {
    CustomFieldValue {
        number: Some(value.to_owned()),
        ..Default::default()
    }
}

fn date(year: i32, month: u32, day: u32) -> CustomFieldValue {
    CustomFieldValue {
        date: CivilDate::from_ymd(year, month, day),
        ..Default::default()
    }
}

fn choices(ids: &[String]) -> CustomFieldValue {
    CustomFieldValue {
        option_ids: Some(ids.to_vec()),
        ..Default::default()
    }
}

fn yes(value: bool) -> CustomFieldValue {
    CustomFieldValue {
        yes: Some(value),
        ..Default::default()
    }
}

fn condition(field: Uuid, test: CustomFieldTest) -> CustomFieldCondition {
    CustomFieldCondition {
        field_id: field,
        test,
        text: None,
        number_from: None,
        number_to: None,
        date_from: None,
        date_to: None,
        option_ids: None,
        yes: None,
    }
}

fn first_detail(error: &AppError) -> (&str, &str) {
    let detail = error.details.first().expect("a field error");
    (detail.field.as_str(), detail.code.as_str())
}

/// The employee codes the list finds with `custom`.
async fn codes(ctx: &Ctx<'_>, custom: ListQuery) -> Result<Vec<String>, AppError> {
    let filter = EmployeeFilter {
        custom,
        ..EmployeeFilter::default()
    };
    let page = PageRequest::new(Some(200), None).unwrap();
    Ok(employees::list(ctx, &filter, &page)
        .await?
        .items
        .into_iter()
        .map(|item| item.employee_code)
        .collect())
}

fn filtered(conditions: Vec<CustomFieldCondition>) -> ListQuery {
    ListQuery {
        conditions,
        columns: Vec::new(),
    }
}

#[tokio::test]
async fn the_type_is_locked_and_a_held_choice_cannot_be_removed() {
    let db = TestDb::create().await;
    let company = Company::new(&db).await;
    let employee = company.employee(&db, "E-1").await;
    context!(ctx, db, company.hr, &ACCESS);

    let size = custom_fields::create(
        &ctx,
        &meta(),
        &input(
            CustomFieldType::SingleChoice,
            CustomFieldCategory::Job,
            "Size",
            vec![option("S"), option("M")],
        ),
    )
    .await
    .unwrap();
    assert_eq!((size.position, size.version, size.options.len()), (1, 1, 2));

    // Another type: refused by the api ...
    let mut retyped = update_of(&size, vec![kept(&size, "S"), kept(&size, "M")]);
    retyped.field_type = CustomFieldType::MultiChoice;
    let error = custom_fields::update(&ctx, &meta(), size.id, &retyped)
        .await
        .unwrap_err();
    assert_eq!(first_detail(&error), ("field_type", "TYPE_LOCKED"));
    // ... and by the database: the runtime role has no right to change the column.
    let mut tx = db.app_user().begin_tenant(&company.tenant).await.unwrap();
    let refused = sqlx::query(
        "UPDATE employee_field_definitions SET field_type = 'TEXT' WHERE tenant_id = $1 AND id = $2",
    )
    .bind(company.tenant.tenant_id.as_uuid())
    .bind(size.id)
    .execute(&mut *tx)
    .await
    .unwrap_err();
    assert_eq!(
        refused
            .as_database_error()
            .and_then(|error| error.code())
            .as_deref(),
        Some("42501")
    );
    tx.rollback().await.unwrap();

    // An employee holds M.
    let medium = option_id(&size, "M");
    custom_fields::update_values(
        &ctx,
        &meta(),
        employee,
        &set(size.id, choices(std::slice::from_ref(&medium))),
    )
    .await
    .unwrap();

    // Leaving out M is refused; nothing changed.
    let error = custom_fields::update(
        &ctx,
        &meta(),
        size.id,
        &update_of(&size, vec![kept(&size, "S")]),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    assert_eq!(first_detail(&error), ("options", "OPTION_IN_USE"));

    // S nobody holds: removed; L is added; M keeps its id.
    let changed = custom_fields::update(
        &ctx,
        &meta(),
        size.id,
        &update_of(&size, vec![kept(&size, "M"), option("L")]),
    )
    .await
    .unwrap();
    assert_eq!(changed.version, 2);
    assert_eq!(option_id(&changed, "M"), medium);
    assert!(changed.options.iter().all(|option| option.label_en != "S"));

    // The version the person saw is checked.
    let error = custom_fields::update(
        &ctx,
        &meta(),
        size.id,
        &update_of(&size, vec![kept(&size, "M")]),
    )
    .await
    .unwrap_err();
    assert_eq!(first_detail(&error), ("expected_version", "STALE_VERSION"));

    // A choice that is not one of the field's is refused as a value.
    let error = custom_fields::update_values(
        &ctx,
        &meta(),
        employee,
        &set(size.id, choices(&["no-such-choice".to_owned()])),
    )
    .await
    .unwrap_err();
    assert_eq!(first_detail(&error), ("values[0].value", "INVALID_VALUE"));
    // A value of another type as well.
    let error = custom_fields::update_values(&ctx, &meta(), employee, &set(size.id, text("M")))
        .await
        .unwrap_err();
    assert_eq!(first_detail(&error), ("values[0].value", "NOT_FOR_TYPE"));

    let audited = company.audit(&db, "people.custom_field").await;
    let actions: Vec<&str> = audited.iter().map(|(action, _)| action.as_str()).collect();
    assert_eq!(
        actions,
        [
            "people.custom_field.create",
            "people.custom_field_value.update",
            "people.custom_field.update"
        ]
    );
    // A JOB value is audited with what it was and what it became.
    assert!(audited[1].1.contains(&medium), "{}", audited[1].1);
}

#[tokio::test]
async fn personal_values_follow_the_personal_right_in_the_file_the_list_and_its_filters() {
    let db = TestDb::create().await;
    let company = Company::new(&db).await;
    let employee = company.employee(&db, "E-1").await;
    context!(hr, db, company.hr, &ACCESS);

    let badge = custom_fields::create(
        &hr,
        &meta(),
        &input(
            CustomFieldType::Text,
            CustomFieldCategory::Job,
            "Badge",
            vec![],
        ),
    )
    .await
    .unwrap();
    let smoker = custom_fields::create(
        &hr,
        &meta(),
        &input(
            CustomFieldType::YesNo,
            CustomFieldCategory::Personal,
            "Smoker",
            vec![],
        ),
    )
    .await
    .unwrap();
    let both = CustomFieldValuesInput {
        values: vec![
            CustomFieldValueInput {
                field_id: badge.id,
                value: Some(text("B-7")),
                expected_version: Some(0),
            },
            CustomFieldValueInput {
                field_id: smoker.id,
                value: Some(yes(true)),
                expected_version: Some(0),
            },
        ],
    };
    let saved = custom_fields::update_values(&hr, &meta(), employee, &both)
        .await
        .unwrap();
    assert_eq!(saved.items.len(), 2);
    assert!(saved.items.iter().all(|item| item.version == 1));

    // Without the personal right: the file shows the JOB field only ...
    context!(clerk, db, company.hr, &FileOnly);
    let seen = custom_fields::values(&clerk, &meta(), employee)
        .await
        .unwrap();
    let ids: Vec<Uuid> = seen.items.iter().map(|item| item.field_id).collect();
    assert_eq!(ids, vec![badge.id]);
    assert_eq!(seen.items[0].value, Some(text("B-7")));
    // ... a PERSONAL value cannot be written ...
    let error =
        custom_fields::update_values(&clerk, &meta(), employee, &set(smoker.id, yes(false)))
            .await
            .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    // ... nor shown as a list column, nor used as a list filter: refused, never an empty column.
    let as_column = ListQuery {
        conditions: Vec::new(),
        columns: vec![smoker.id],
    };
    assert_eq!(
        codes(&clerk, as_column).await.unwrap_err().code,
        ErrorCode::Forbidden
    );
    let mut is_smoker = condition(smoker.id, CustomFieldTest::Is);
    is_smoker.yes = Some(true);
    assert_eq!(
        codes(&clerk, filtered(vec![is_smoker.clone()]))
            .await
            .unwrap_err()
            .code,
        ErrorCode::Forbidden
    );
    // The JOB field works for him as a column.
    let filter = EmployeeFilter {
        custom: ListQuery {
            conditions: Vec::new(),
            columns: vec![badge.id],
        },
        ..EmployeeFilter::default()
    };
    let page = PageRequest::new(Some(50), None).unwrap();
    let listed = employees::list(&clerk, &filter, &page).await.unwrap();
    assert_eq!(listed.items[0].custom_values.len(), 1);
    assert_eq!(listed.items[0].custom_values[0].value, Some(text("B-7")));
    // HR with the personal right filters by it.
    assert_eq!(
        codes(&hr, filtered(vec![is_smoker])).await.unwrap(),
        ["E-1"]
    );

    // The personal value is audited like the rest of the private file: which field, never the value. HR opens
    // the file (the clerk's opening above showed no personal field, so it wrote no view row).
    let opened = custom_fields::values(&hr, &meta(), employee).await.unwrap();
    assert_eq!(opened.items.len(), 2);
    let personal = company.audit(&db, "people.personal.").await;
    let (action, written) = personal
        .iter()
        .find(|(action, _)| action == "people.personal.update")
        .unwrap();
    assert_eq!(action, "people.personal.update");
    assert!(written.contains("CUSTOM_FIELDS") && written.contains(&smoker.id.to_string()));
    assert!(!written.contains("true"), "{written}");
    assert!(
        personal
            .iter()
            .any(|(action, _)| action == "people.personal.view")
    );
    // The stale version of a value is refused.
    let stale = CustomFieldValuesInput {
        values: vec![CustomFieldValueInput {
            field_id: badge.id,
            value: Some(text("B-8")),
            expected_version: Some(0),
        }],
    };
    let error = custom_fields::update_values(&hr, &meta(), employee, &stale)
        .await
        .unwrap_err();
    assert_eq!(
        first_detail(&error),
        ("values[0].expected_version", "STALE_VERSION")
    );
}

#[tokio::test]
async fn another_company_neither_sees_nor_uses_a_field() {
    let db = TestDb::create().await;
    let a = Company::new(&db).await;
    let b = Company::new(&db).await;
    let a_employee = a.employee(&db, "A-1").await;
    let b_employee = b.employee(&db, "B-1").await;
    context!(ctx_a, db, a.hr, &ACCESS);
    context!(ctx_b, db, b.hr, &ACCESS);
    let field = custom_fields::create(
        &ctx_a,
        &meta(),
        &input(
            CustomFieldType::Text,
            CustomFieldCategory::Job,
            "Badge",
            vec![],
        ),
    )
    .await
    .unwrap();
    custom_fields::update_values(
        &ctx_a,
        &meta(),
        a_employee,
        &set(field.id, text("secret-ish")),
    )
    .await
    .unwrap();

    assert!(
        custom_fields::list(&ctx_b, true)
            .await
            .unwrap()
            .items
            .is_empty()
    );
    let error = custom_fields::update(&ctx_b, &meta(), field.id, &update_of(&field, vec![]))
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    let error = custom_fields::delete(&ctx_b, &meta(), field.id, field.version)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    // A's employee is not B's; A's field is not B's.
    let error = custom_fields::values(&ctx_b, &meta(), a_employee)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    let error =
        custom_fields::update_values(&ctx_b, &meta(), b_employee, &set(field.id, text("x")))
            .await
            .unwrap_err();
    assert_eq!(first_detail(&error), ("values[0].field_id", "NOT_FOUND"));
    let mut has = condition(field.id, CustomFieldTest::Contains);
    has.text = Some("secret".to_owned());
    let error = codes(&ctx_b, filtered(vec![has.clone()]))
        .await
        .unwrap_err();
    assert_eq!(
        first_detail(&error),
        ("custom_filters[0].field_id", "NOT_FOUND")
    );
    let as_column = ListQuery {
        conditions: Vec::new(),
        columns: vec![field.id],
    };
    let error = codes(&ctx_b, as_column).await.unwrap_err();
    assert_eq!(first_detail(&error), ("custom_columns", "NOT_FOUND"));
    // The group accessor runs in a company's transaction and sees only its own fields.
    let mut tx = db.app_user().begin_tenant(&b.tenant).await.unwrap();
    assert!(
        custom_fields::employees_matching(&mut tx, &[has])
            .await
            .is_err()
    );
    assert!(
        custom_fields::values_of(&mut tx, field.id, &[a_employee])
            .await
            .unwrap()
            .is_empty()
    );
    tx.rollback().await.unwrap();
    assert_eq!(a.stored_values(&db, field.id).await, 1);
}

#[tokio::test]
async fn the_list_filters_by_every_kind_of_value() {
    let db = TestDb::create().await;
    let company = Company::new(&db).await;
    let one = company.employee(&db, "E-1").await;
    let two = company.employee(&db, "E-2").await;
    company.employee(&db, "E-3").await;
    context!(ctx, db, company.hr, &ACCESS);
    let create = |field_type, label: &'static str, options| {
        let ctx = &ctx;
        async move {
            custom_fields::create(
                ctx,
                &meta(),
                &input(field_type, CustomFieldCategory::Job, label, options),
            )
            .await
            .unwrap()
        }
    };
    let note = create(CustomFieldType::Text, "Note", vec![]).await;
    let years = create(CustomFieldType::Number, "Years", vec![]).await;
    let since = create(CustomFieldType::Date, "Since", vec![]).await;
    let skills = create(
        CustomFieldType::MultiChoice,
        "Skills",
        vec![option("Arabic"), option("Excel"), option("Driving")],
    )
    .await;
    let remote = create(CustomFieldType::YesNo, "Remote", vec![]).await;
    let arabic = option_id(&skills, "Arabic");
    let excel = option_id(&skills, "Excel");
    let driving = option_id(&skills, "Driving");

    let values = |list: Vec<(Uuid, CustomFieldValue)>| CustomFieldValuesInput {
        values: list
            .into_iter()
            .map(|(field_id, value)| CustomFieldValueInput {
                field_id,
                value: Some(value),
                expected_version: None,
            })
            .collect(),
    };
    custom_fields::update_values(
        &ctx,
        &meta(),
        one,
        &values(vec![
            (note.id, text("Night Shift lead")),
            (years.id, number("2.5")),
            (since.id, date(2024, 3, 1)),
            (skills.id, choices(&[excel.clone(), arabic.clone()])),
            (remote.id, yes(true)),
        ]),
    )
    .await
    .unwrap();
    custom_fields::update_values(
        &ctx,
        &meta(),
        two,
        &values(vec![
            (note.id, text("day shift")),
            (years.id, number("10")),
            (since.id, date(2019, 12, 31)),
            (skills.id, choices(std::slice::from_ref(&driving))),
            (remote.id, yes(false)),
        ]),
    )
    .await
    .unwrap();

    let mut contains = condition(note.id, CustomFieldTest::Contains);
    contains.text = Some("SHIFT".to_owned());
    let mut few_years = condition(years.id, CustomFieldTest::Between);
    few_years.number_to = Some("3".to_owned());
    let mut recent = condition(since.id, CustomFieldTest::Between);
    recent.date_from = CivilDate::from_ymd(2020, 1, 1);
    recent.date_to = CivilDate::from_ymd(2024, 3, 1);
    let mut speaks = condition(skills.id, CustomFieldTest::AnyOf);
    speaks.option_ids = Some(vec![arabic.clone(), driving.clone()]);
    let mut not_remote = condition(remote.id, CustomFieldTest::Is);
    not_remote.yes = Some(false);
    let mut night = condition(note.id, CustomFieldTest::Contains);
    night.text = Some("night".to_owned());

    let cases: [(Vec<CustomFieldCondition>, &[&str]); 9] = [
        (vec![contains.clone()], &["E-1", "E-2"]),
        (vec![few_years.clone()], &["E-1"]),
        (vec![recent], &["E-1"]),
        (vec![speaks], &["E-1", "E-2"]),
        (vec![not_remote], &["E-2"]),
        (
            vec![condition(note.id, CustomFieldTest::Set)],
            &["E-1", "E-2"],
        ),
        (vec![condition(note.id, CustomFieldTest::NotSet)], &["E-3"]),
        // All conditions must hold.
        (vec![contains, few_years.clone()], &["E-1"]),
        (
            vec![night, condition(remote.id, CustomFieldTest::NotSet)],
            &[],
        ),
    ];
    for (conditions, expected) in cases {
        let found = codes(&ctx, filtered(conditions.clone())).await.unwrap();
        assert_eq!(found, expected, "{conditions:?}");
    }

    // A test that does not fit the type, and an empty range, are refused.
    let error = codes(
        &ctx,
        filtered(vec![condition(years.id, CustomFieldTest::Contains)]),
    )
    .await
    .unwrap_err();
    assert_eq!(
        first_detail(&error),
        ("custom_filters[0].test", "NOT_FOR_TYPE")
    );
    let error = codes(
        &ctx,
        filtered(vec![condition(years.id, CustomFieldTest::Between)]),
    )
    .await
    .unwrap_err();
    assert_eq!(
        first_detail(&error),
        ("custom_filters[0].number_from", "INVALID_VALUE")
    );

    // The same query serves groups (T-0172).
    let mut tx = db.app_user().begin_tenant(&company.tenant).await.unwrap();
    assert_eq!(
        custom_fields::employees_matching(&mut tx, &[few_years])
            .await
            .unwrap(),
        vec![one]
    );
    let held = custom_fields::values_of(&mut tx, skills.id, &[one, two])
        .await
        .unwrap();
    // Stored in the order of the choices, whatever order they were sent in.
    assert_eq!(held[&one].option_ids, Some(vec![arabic, excel]));
    tx.rollback().await.unwrap();
}

#[tokio::test]
async fn a_field_with_values_is_archived_and_a_required_value_stays() {
    let db = TestDb::create().await;
    let company = Company::new(&db).await;
    let employee = company.employee(&db, "E-1").await;
    context!(ctx, db, company.hr, &ACCESS);

    let unused = custom_fields::create(
        &ctx,
        &meta(),
        &input(
            CustomFieldType::Date,
            CustomFieldCategory::Job,
            "Unused",
            vec![],
        ),
    )
    .await
    .unwrap();
    let removed = custom_fields::delete(&ctx, &meta(), unused.id, unused.version)
        .await
        .unwrap();
    assert_eq!(removed.result, CustomFieldRemoval::Deleted);
    assert!(
        custom_fields::list(&ctx, true)
            .await
            .unwrap()
            .items
            .is_empty()
    );

    let mut required = input(
        CustomFieldType::Number,
        CustomFieldCategory::Job,
        "Locker",
        vec![],
    );
    required.required = true;
    let locker = custom_fields::create(&ctx, &meta(), &required)
        .await
        .unwrap();
    let before = custom_fields::values(&ctx, &meta(), employee)
        .await
        .unwrap();
    assert_eq!(before.missing_required, vec![locker.id]);
    custom_fields::update_values(&ctx, &meta(), employee, &set(locker.id, number("12")))
        .await
        .unwrap();
    let clear = CustomFieldValuesInput {
        values: vec![CustomFieldValueInput {
            field_id: locker.id,
            value: None,
            expected_version: None,
        }],
    };
    let error = custom_fields::update_values(&ctx, &meta(), employee, &clear)
        .await
        .unwrap_err();
    assert_eq!(first_detail(&error), ("values[0].value", "REQUIRED"));

    // With a value: archived, hidden, the value kept; a stale version is refused.
    let error = custom_fields::delete(&ctx, &meta(), locker.id, locker.version + 1)
        .await
        .unwrap_err();
    assert_eq!(first_detail(&error), ("expected_version", "STALE_VERSION"));
    let archived = custom_fields::delete(&ctx, &meta(), locker.id, locker.version)
        .await
        .unwrap();
    assert_eq!(archived.result, CustomFieldRemoval::Archived);
    assert_eq!(company.stored_values(&db, locker.id).await, 1);
    assert!(
        custom_fields::list(&ctx, false)
            .await
            .unwrap()
            .items
            .is_empty()
    );
    let hidden = custom_fields::values(&ctx, &meta(), employee)
        .await
        .unwrap();
    assert!(hidden.items.is_empty() && hidden.missing_required.is_empty());
    // The database itself refuses to delete a field that holds values.
    let mut tx = db.app_user().begin_tenant(&company.tenant).await.unwrap();
    let refused =
        sqlx::query("DELETE FROM employee_field_definitions WHERE tenant_id = $1 AND id = $2")
            .bind(company.tenant.tenant_id.as_uuid())
            .bind(locker.id)
            .execute(&mut *tx)
            .await
            .unwrap_err();
    assert_eq!(
        refused
            .as_database_error()
            .and_then(|error| error.code())
            .as_deref(),
        Some("23503")
    );
    tx.rollback().await.unwrap();

    // Restored with its value.
    let listed = custom_fields::list(&ctx, true).await.unwrap();
    let restored = custom_fields::restore(&ctx, &meta(), locker.id, listed.items[0].version)
        .await
        .unwrap();
    assert!(!restored.archived && restored.value_count == Some(1));
    let back = custom_fields::values(&ctx, &meta(), employee)
        .await
        .unwrap();
    assert_eq!(back.items[0].value, Some(number("12")));
}

/// q575-1 / q575-2: the category is locked like the type (api and database), a PERSONAL field is
/// defined, changed, archived and restored only with the personal-data right, and the count of its
/// values is not shown to a reader without that right.
#[tokio::test]
async fn the_category_is_locked_and_a_personal_field_belongs_to_the_personal_right() {
    let db = TestDb::create().await;
    let company = Company::new(&db).await;
    let employee = company.employee(&db, "E-1").await;
    context!(hr, db, company.hr, &ACCESS);
    context!(clerk, db, company.hr, &FileOnly);

    let smoker = custom_fields::create(
        &hr,
        &meta(),
        &input(
            CustomFieldType::YesNo,
            CustomFieldCategory::Personal,
            "Smoker",
            vec![],
        ),
    )
    .await
    .unwrap();
    custom_fields::update_values(&hr, &meta(), employee, &set(smoker.id, yes(true)))
        .await
        .unwrap();

    // Without the personal right: no PERSONAL field can be made, changed, archived or restored.
    let error = custom_fields::create(
        &clerk,
        &meta(),
        &input(
            CustomFieldType::Text,
            CustomFieldCategory::Personal,
            "Religion",
            vec![],
        ),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    let error = custom_fields::update(&clerk, &meta(), smoker.id, &update_of(&smoker, vec![]))
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    let error = custom_fields::delete(&clerk, &meta(), smoker.id, smoker.version)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    let error = custom_fields::restore(&clerk, &meta(), smoker.id, smoker.version)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    // A JOB field he may make.
    let badge = custom_fields::create(
        &clerk,
        &meta(),
        &input(
            CustomFieldType::Text,
            CustomFieldCategory::Job,
            "Badge",
            vec![],
        ),
    )
    .await
    .unwrap();

    // Not even HR moves a field between personal and job data ...
    let mut moved = update_of(&smoker, vec![]);
    moved.category = CustomFieldCategory::Job;
    let error = custom_fields::update(&hr, &meta(), smoker.id, &moved)
        .await
        .unwrap_err();
    assert_eq!(first_detail(&error), ("category", "CATEGORY_LOCKED"));
    let mut moved = update_of(&badge, vec![]);
    moved.category = CustomFieldCategory::Personal;
    let error = custom_fields::update(&clerk, &meta(), badge.id, &moved)
        .await
        .unwrap_err();
    assert_eq!(first_detail(&error), ("category", "CATEGORY_LOCKED"));
    // ... and the database refuses it to the runtime role as well.
    let mut tx = db.app_user().begin_tenant(&company.tenant).await.unwrap();
    let refused = sqlx::query(
        "UPDATE employee_field_definitions SET category = 'JOB' WHERE tenant_id = $1 AND id = $2",
    )
    .bind(company.tenant.tenant_id.as_uuid())
    .bind(smoker.id)
    .execute(&mut *tx)
    .await
    .unwrap_err();
    assert_eq!(
        refused
            .as_database_error()
            .and_then(|error| error.code())
            .as_deref(),
        Some("42501")
    );
    tx.rollback().await.unwrap();

    // The count of a PERSONAL field's values is the personal reader's only; a JOB count is everybody's.
    let count = |list: &custom_fields::CustomFieldList, id: Uuid| {
        list.items
            .iter()
            .find(|field| field.id == id)
            .unwrap()
            .value_count
    };
    let seen_by_clerk = custom_fields::list(&clerk, true).await.unwrap();
    assert_eq!(count(&seen_by_clerk, smoker.id), None);
    assert_eq!(count(&seen_by_clerk, badge.id), Some(0));
    let seen_by_hr = custom_fields::list(&hr, true).await.unwrap();
    assert_eq!(count(&seen_by_hr, smoker.id), Some(1));
    // The field is still the same PERSONAL field with its value.
    let mut tx = db.app_user().begin_tenant(&company.tenant).await.unwrap();
    let category: String = sqlx::query_scalar(
        "SELECT category FROM employee_field_definitions WHERE tenant_id = $1 AND id = $2",
    )
    .bind(company.tenant.tenant_id.as_uuid())
    .bind(smoker.id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(category, "PERSONAL");
    tx.rollback().await.unwrap();
    assert_eq!(company.stored_values(&db, smoker.id).await, 1);
}
