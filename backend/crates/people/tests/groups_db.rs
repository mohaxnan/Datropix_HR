//! T-0172: employee groups on PostgreSQL (TestDb, RLS), through the real people directory and the
//! real approvals engine. Synthetic data only.
//!
//! Org tree: company ← warehouse ← shelves; an office beside the warehouse. "Warehouse staff past
//! probation" = unit warehouse (and below) AND not in probation.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::testing::{member, member_with_role, tenant_with_roles};
use access::{
    AccessControl, Caller, DataScope, DefaultRole, Grants, GrantsFuture, Permission, Principal,
    Registry, RoleAccess,
};
use approvals::Approvals;
use approvals::audience::Audience;
use approvals::chain::{OnTimeout, StepActor, StepSpec};
use approvals::config::{ChainInput, RequestTypeInput, SubmitMode};
use approvals::requests::{self, SubmitInput};
use audit::RequestMeta;
use db::TenantTx;
use db::testing::TestDb;
use kernel::{AppError, ErrorCode, PageRequest, SystemClock, TenantContext};
use people::Ctx;
use people::custom_fields::{
    self, CustomField, CustomFieldCategory, CustomFieldInput, CustomFieldOptionInput,
    CustomFieldRemoval, CustomFieldType, CustomFieldUpdate, CustomFieldValue,
    CustomFieldValueInput, CustomFieldValuesInput,
};
use people::directory::PeopleDirectory;
use people::employees::{self, EmployeeFilter};
use people::groups::rules::{
    GroupCondition, GroupConditionField, GroupRuleSet, GroupRules, NamedMode,
};
use people::groups::uses::GroupUseKind;
use people::groups::{
    self, Group, GroupInput, GroupKind, GroupMembers, GroupMembershipInput, MemberReason,
    NamedPersonInput,
};
use serde_json::json;
use uuid::Uuid;

const REGISTRY: Registry = Registry::new(&[
    access::PERMISSIONS,
    approvals::PERMISSIONS,
    people::PERMISSIONS,
]);
static ACCESS: RoleAccess = RoleAccess;

/// T-0240: the rights of the employee file (whole company) without the right on personal data.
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
static FILE_ONLY: FileOnly = FileOnly;

/// T-0240 q593: every right of the company except the personal-data ones (a request-type manager
/// who may not read personal data).
struct NoPersonal;

impl AccessControl for NoPersonal {
    fn grants<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _principal: &'a Principal,
        permission: Permission,
    ) -> GrantsFuture<'a> {
        let allowed = permission != people::PERSONAL_READ && permission != people::PERSONAL_WRITE;
        Box::pin(async move {
            Ok(if allowed {
                Grants::new([DataScope::All])
            } else {
                Grants::none()
            })
        })
    }
}
static NO_PERSONAL: NoPersonal = NoPersonal;

#[derive(Clone, Copy)]
struct Person {
    employee: Uuid,
    user: Principal,
}

/// One company in a (shared) test database.
struct World {
    db: Arc<TestDb>,
    tenant: TenantContext,
    legal_entity: Uuid,
    hr: Principal,
    warehouse: Uuid,
    shelves: Uuid,
    office: Uuid,
}

impl World {
    async fn new() -> World {
        World::company(Arc::new(TestDb::create().await)).await
    }

    /// A company with the same tree in `db`.
    async fn company(db: Arc<TestDb>) -> World {
        let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
        let hr = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
        let legal_entity = insert_legal_entity(&db, tenant).await;
        let company = insert_unit(&db, tenant, "Company", None).await;
        let warehouse = insert_unit(&db, tenant, "Warehouse", Some(company)).await;
        let shelves = insert_unit(&db, tenant, "Shelves", Some(warehouse)).await;
        let office = insert_unit(&db, tenant, "Office", Some(company)).await;
        World {
            db,
            tenant,
            legal_entity,
            hr,
            warehouse,
            shelves,
            office,
        }
    }

    /// An ACTIVE employee hired 2020-01-01 with his own user; `probation_ends_in` days from today
    /// (negative = ended) on his contract.
    async fn person(&self, code: &str, unit: Uuid, probation_ends_in: i32) -> Person {
        let mut tx = self.db.app_user().begin_tenant(&self.tenant).await.unwrap();
        let employee: Uuid = sqlx::query_scalar(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
             family_name_en, nationality, gender, hire_date, legal_entity_id, org_unit_id) \
             VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', $2, 'SAU', 'MALE', DATE '2020-01-01', $3, $4) \
             RETURNING id",
        )
        .bind(self.tenant.tenant_id.as_uuid())
        .bind(code)
        .bind(self.legal_entity)
        .bind(unit)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, probation_end_date, \
             weekly_hours, basic_salary) \
             VALUES ($1, $2, 'INDEFINITE', DATE '2020-01-01', CURRENT_DATE + $3, 48, 500000)",
        )
        .bind(self.tenant.tenant_id.as_uuid())
        .bind(employee)
        .bind(probation_ends_in)
        .execute(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
        let user = member_with_role(
            self.db.migrator(),
            self.db.app_user(),
            self.tenant,
            DefaultRole::Employee,
        )
        .await;
        let mut tx = self.db.app_user().begin_tenant(&self.tenant).await.unwrap();
        people::directory::seed_user_link(&mut tx, employee, user.membership_id)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        Person { employee, user }
    }

    /// What an applied employment change does: the employee works in `unit` from now on.
    async fn move_to(&self, employee: Uuid, unit: Uuid) {
        let mut tx = self.db.app_user().begin_tenant(&self.tenant).await.unwrap();
        sqlx::query("UPDATE employees SET org_unit_id = $3 WHERE tenant_id = $1 AND id = $2")
            .bind(self.tenant.tenant_id.as_uuid())
            .bind(employee)
            .bind(unit)
            .execute(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    fn engine(&self) -> Approvals {
        Approvals::new(
            self.db.app_user().clone(),
            Arc::new(PeopleDirectory),
            Arc::new(SystemClock),
        )
    }

    async fn create(&self, input: &GroupInput) -> Result<Group, AppError> {
        let hr = caller(self.hr);
        groups::create(&ctx(&self.db, &hr), &RequestMeta::default(), input).await
    }

    async fn members(&self, by: Principal, group: Uuid) -> Result<GroupMembers, AppError> {
        let by = caller(by);
        groups::members(&ctx(&self.db, &by), group).await
    }

    /// A published request type with one HR step, offered to `audience`.
    async fn request_type(&self, code: &str, audience: &Audience) -> Result<Uuid, AppError> {
        let engine = self.engine();
        let hr = caller(self.hr);
        let meta = RequestMeta::default();
        let created = approvals::config::create_type(
            &engine,
            &hr,
            &meta,
            &RequestTypeInput {
                code: Some(code.into()),
                name_ar: "طلب تجريبي".into(),
                name_en: "Synthetic request".into(),
                module: Some("leave".into()),
                enabled: Some(true),
                submit_mode: Some(SubmitMode::Both),
                ..RequestTypeInput::default()
            },
        )
        .await
        .unwrap();
        approvals::config::create_chain(
            &engine,
            &hr,
            &meta,
            created.id,
            &ChainInput {
                after_actions: None,
                name: "Only path".into(),
                priority: 0,
                condition: None,
                steps: vec![StepSpec {
                    actor: StepActor::Role,
                    membership_id: None,
                    role_code: Some("hr_admin".into()),
                    manager_level: None,
                    sla_days: 0,
                    on_timeout: OnTimeout::Escalate,
                    if_no_actor: None,
                    reassign_to_membership_id: None,
                }],
                active: true,
            },
        )
        .await
        .unwrap();
        self.set_audience(created.id, audience).await?;
        Ok(created.id)
    }

    async fn set_audience(&self, request_type: Uuid, audience: &Audience) -> Result<(), AppError> {
        approvals::config::set_audience(
            &self.engine(),
            &caller(self.hr),
            &RequestMeta::default(),
            request_type,
            audience,
        )
        .await
        .map(|_| ())
    }

    /// The codes of the request types `by` may submit for himself now.
    async fn offered(&self, by: Principal) -> Vec<String> {
        approvals::designer::available(&self.engine(), &caller(by), None)
            .await
            .unwrap()
            .items
            .into_iter()
            .map(|item| item.code)
            .collect()
    }

    async fn submit(&self, by: Principal, code: &str) -> Result<(), AppError> {
        let mut tx = self.db.app_user().begin_tenant(&by.tenant).await.unwrap();
        let sent = requests::submit_in(
            &self.engine(),
            &mut tx,
            &caller(by),
            &RequestMeta::default(),
            &SubmitInput {
                request_type_code: code.into(),
                subject_ref: None,
                entity_ref: None,
                facts: None,
            },
        )
        .await;
        match sent {
            Ok(_) => {
                tx.commit().await.unwrap();
                Ok(())
            }
            Err(error) => Err(error),
        }
    }
}

fn caller(principal: Principal) -> Caller<'static> {
    Caller {
        principal,
        access: &ACCESS,
    }
}

fn ctx<'a>(db: &'a TestDb, caller: &'a Caller<'a>) -> Ctx<'a> {
    Ctx {
        database: db.app_user(),
        keyring: None,
        caller,
    }
}

async fn insert_legal_entity(db: &TestDb, tenant: TenantContext) -> Uuid {
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let id = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', 'Synthetic') RETURNING id",
    )
    .bind(tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

async fn insert_unit(db: &TestDb, tenant: TenantContext, name: &str, parent: Option<Uuid>) -> Uuid {
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let id = sqlx::query_scalar(
        "INSERT INTO org_units (tenant_id, name_ar, name_en, parent_id) VALUES ($1, 'وحدة', $2, $3) RETURNING id",
    )
    .bind(tenant.tenant_id.as_uuid())
    .bind(name)
    .bind(parent)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

fn condition(field: GroupConditionField) -> GroupCondition {
    GroupCondition {
        field,
        ids: Vec::new(),
        values: Vec::new(),
        min: None,
        max: None,
        in_probation: None,
        field_id: None,
    }
}

/// Unit `unit` (and below) AND past probation.
fn past_probation_in(unit: Uuid) -> GroupRules {
    GroupRules {
        include: vec![GroupRuleSet {
            conditions: vec![
                GroupCondition {
                    ids: vec![unit],
                    ..condition(GroupConditionField::OrgUnit)
                },
                GroupCondition {
                    in_probation: Some(false),
                    ..condition(GroupConditionField::Probation)
                },
            ],
        }],
        exclude: Vec::new(),
    }
}

fn dynamic(name: &str, rules: GroupRules, people: Vec<NamedPersonInput>) -> GroupInput {
    GroupInput {
        name_ar: format!("مجموعة {name}"),
        name_en: name.into(),
        description: None,
        kind: GroupKind::Dynamic,
        rules,
        people,
        manager_employee_id: None,
        extra_manager_ids: Vec::new(),
    }
}

fn named(employee: Uuid, mode: NamedMode) -> NamedPersonInput {
    NamedPersonInput {
        employee_id: employee,
        mode,
    }
}

/// (employee, reason, rule set) of each listed member.
fn why(members: &GroupMembers) -> Vec<(Uuid, MemberReason, Option<i32>)> {
    let mut rows: Vec<_> = members
        .items
        .iter()
        .map(|m| (m.employee.id, m.reason, m.rule_set))
        .collect();
    rows.sort_unstable_by_key(|row| row.0);
    rows
}

fn sorted(
    mut rows: Vec<(Uuid, MemberReason, Option<i32>)>,
) -> Vec<(Uuid, MemberReason, Option<i32>)> {
    rows.sort_unstable_by_key(|row| row.0);
    rows
}

fn code_of(error: &AppError) -> (ErrorCode, &str, &str) {
    (
        error.code,
        error.details[0].field.as_str(),
        error.details[0].code.as_str(),
    )
}

#[tokio::test]
async fn members_follow_the_rules_with_why_and_names_win() {
    let w = World::new().await;
    let picker = w.person("PICKER", w.shelves, -1).await;
    let trainee = w.person("TRAINEE", w.warehouse, 30).await;
    let clerk = w.person("CLERK", w.office, -1).await;
    let banned = w.person("BANNED", w.warehouse, -1).await;
    let rules = past_probation_in(w.warehouse);
    let people = vec![
        named(clerk.employee, NamedMode::Include),
        named(banned.employee, NamedMode::Exclude),
    ];
    let expected = sorted(vec![
        (picker.employee, MemberReason::RuleSet, Some(0)),
        (clerk.employee, MemberReason::Named, None),
    ]);

    // The live preview of the unsaved definition.
    let hr = caller(w.hr);
    let preview = groups::preview(
        &ctx(&w.db, &hr),
        &GroupMembershipInput {
            kind: GroupKind::Dynamic,
            rules: rules.clone(),
            people: people.clone(),
        },
    )
    .await
    .unwrap();
    assert_eq!(why(&preview), expected);
    assert_eq!(preview.total, 2);
    assert!(!preview.limited);

    // Saved: the same members, counted.
    let group = w
        .create(&dynamic("Warehouse", rules, people))
        .await
        .unwrap();
    assert_eq!((group.member_count, group.version), (Some(2), 1));
    assert_eq!(group.people.len(), 2);
    let members = w.members(w.hr, group.id).await.unwrap();
    assert_eq!(why(&members), expected);
    let listed = groups::list(&ctx(&w.db, &hr)).await.unwrap();
    assert_eq!(listed.items[0].member_count, Some(2));

    // A new joiner past probation enters by himself; one moved out leaves by himself.
    let joiner = w.person("JOINER", w.warehouse, -10).await;
    w.move_to(picker.employee, w.office).await;
    let members = w.members(w.hr, group.id).await.unwrap();
    assert_eq!(
        why(&members),
        sorted(vec![
            (joiner.employee, MemberReason::RuleSet, Some(0)),
            (clerk.employee, MemberReason::Named, None),
        ])
    );
    assert!(
        !members
            .items
            .iter()
            .any(|m| m.employee.id == trainee.employee)
    );

    // An exclude rule set wins over a name and over the include set.
    let mut rules = past_probation_in(w.warehouse);
    rules.exclude.push(GroupRuleSet {
        conditions: vec![GroupCondition {
            ids: vec![w.office],
            ..condition(GroupConditionField::OrgUnit)
        }],
    });
    let preview = groups::preview(
        &ctx(&w.db, &hr),
        &GroupMembershipInput {
            kind: GroupKind::Dynamic,
            rules,
            people: vec![
                named(clerk.employee, NamedMode::Include),
                named(banned.employee, NamedMode::Exclude),
            ],
        },
    )
    .await
    .unwrap();
    assert_eq!(
        why(&preview),
        vec![(joiner.employee, MemberReason::RuleSet, Some(0))]
    );

    // An empty group is allowed and has nobody.
    let empty = w
        .create(&dynamic("Empty", GroupRules::default(), Vec::new()))
        .await
        .unwrap();
    assert_eq!(empty.member_count, Some(0));
    assert!(w.members(w.hr, empty.id).await.unwrap().items.is_empty());

    // The changes are audited with ids only.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE tenant_id = $1 AND action = 'people.group.create'",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(audited, 2);
}

#[tokio::test]
async fn a_static_group_is_a_named_list_and_the_shape_is_checked() {
    let w = World::new().await;
    let one = w.person("ONE", w.office, -1).await;
    let mut input = GroupInput {
        kind: GroupKind::Static,
        ..dynamic(
            "List",
            GroupRules::default(),
            vec![named(one.employee, NamedMode::Include)],
        )
    };
    let group = w.create(&input).await.unwrap();
    assert_eq!(group.member_count, Some(1));

    // Rules or a left-out person in a static list; a duplicate name; a person twice.
    input.rules = past_probation_in(w.office);
    input.people.push(named(one.employee, NamedMode::Exclude));
    let error = w.create(&input).await.unwrap_err();
    let mut fields: Vec<(String, String)> = error
        .details
        .into_iter()
        .map(|d| (d.field, d.code))
        .collect();
    fields.sort();
    assert_eq!(
        fields,
        [
            ("people[1].employee_id".to_owned(), "DUPLICATE".to_owned()),
            ("people[1].mode".to_owned(), "NOT_ALLOWED".to_owned()),
            ("rules".to_owned(), "NOT_ALLOWED".to_owned()),
        ]
    );
    let again = w
        .create(&GroupInput {
            name_ar: "قائمة أخرى".into(),
            ..dynamic("List", GroupRules::default(), Vec::new())
        })
        .await
        .unwrap_err();
    assert_eq!(
        code_of(&again),
        (ErrorCode::Conflict, "name_en", "DUPLICATE")
    );
}

#[tokio::test]
async fn another_companys_ids_are_refused_and_its_groups_are_not_found() {
    let w = World::new().await;
    let other = World::company(Arc::clone(&w.db)).await;
    let theirs = other.person("THEIRS", other.warehouse, -1).await;
    let their_group = other
        .create(&dynamic(
            "Theirs",
            past_probation_in(other.warehouse),
            Vec::new(),
        ))
        .await
        .unwrap();

    // Their unit in our rules, their employee named, their employee as manager: NOT_FOUND.
    let mut input = dynamic(
        "Ours",
        past_probation_in(other.warehouse),
        vec![named(theirs.employee, NamedMode::Include)],
    );
    input.manager_employee_id = Some(theirs.employee);
    let error = w.create(&input).await.unwrap_err();
    let mut fields: Vec<(String, String)> = error
        .details
        .into_iter()
        .map(|d| (d.field, d.code))
        .collect();
    fields.sort();
    assert_eq!(
        fields,
        [
            ("manager_employee_id".to_owned(), "NOT_FOUND".to_owned()),
            ("people[0].employee_id".to_owned(), "NOT_FOUND".to_owned()),
            (
                "rules.include[0].conditions[0].ids".to_owned(),
                "NOT_FOUND".to_owned()
            ),
        ]
    );

    // Their group from our company: 404 everywhere; never in our list.
    let hr = caller(w.hr);
    let ours = ctx(&w.db, &hr);
    let meta = RequestMeta::default();
    let not_found = |result: Result<(), AppError>| {
        assert_eq!(result.unwrap_err().code, ErrorCode::NotFound);
    };
    not_found(groups::get(&ours, their_group.id).await.map(|_| ()));
    not_found(groups::members(&ours, their_group.id).await.map(|_| ()));
    not_found(groups::list_uses(&ours, their_group.id).await.map(|_| ()));
    not_found(
        groups::update(
            &ours,
            &meta,
            their_group.id,
            1,
            &dynamic("X", GroupRules::default(), Vec::new()),
        )
        .await
        .map(|_| ()),
    );
    not_found(groups::delete(&ours, &meta, their_group.id, 1).await);
    assert!(groups::list(&ours).await.unwrap().items.is_empty());

    // Their group in our request-type audience admits nobody and is refused on save.
    let audience = Audience {
        group_ids: vec![their_group.id],
        ..Audience::default()
    };
    let error = w.request_type("theirs_group", &audience).await.unwrap_err();
    assert_eq!(
        code_of(&error),
        (ErrorCode::ValidationFailed, "group_ids[0]", "NOT_FOUND")
    );
}

#[tokio::test]
async fn a_change_names_the_version_read_and_the_same_values_change_nothing() {
    let w = World::new().await;
    let hr = caller(w.hr);
    let c = ctx(&w.db, &hr);
    let meta = RequestMeta::default();
    let input = dynamic("Versioned", past_probation_in(w.warehouse), Vec::new());
    let group = w.create(&input).await.unwrap();

    let same = groups::update(&c, &meta, group.id, 1, &input)
        .await
        .unwrap();
    assert_eq!(same.version, 1);
    let mut changed = input.clone();
    changed.description = Some("Synthetic".into());
    let after = groups::update(&c, &meta, group.id, 1, &changed)
        .await
        .unwrap();
    assert_eq!(after.version, 2);

    // The page that still shows version 1: refused, nothing changes.
    let stale = groups::update(&c, &meta, group.id, 1, &input)
        .await
        .unwrap_err();
    assert_eq!(
        code_of(&stale),
        (ErrorCode::Conflict, "expected_version", "STALE_VERSION")
    );
    let stale = groups::delete(&c, &meta, group.id, 1).await.unwrap_err();
    assert_eq!(
        code_of(&stale),
        (ErrorCode::Conflict, "expected_version", "STALE_VERSION")
    );
    assert_eq!(groups::get(&c, group.id).await.unwrap().version, 2);
    groups::delete(&c, &meta, group.id, 2).await.unwrap();
    assert_eq!(
        groups::get(&c, group.id).await.unwrap_err().code,
        ErrorCode::NotFound
    );
}

#[tokio::test]
async fn a_group_offers_a_request_type_to_its_members_only_and_cannot_be_deleted_while_used() {
    let w = World::new().await;
    let member = w.person("MEMBER", w.shelves, -1).await;
    let outsider = w.person("OUTSIDER", w.office, -1).await;
    let group = w
        .create(&dynamic(
            "Warehouse",
            past_probation_in(w.warehouse),
            Vec::new(),
        ))
        .await
        .unwrap();
    let audience = Audience {
        group_ids: vec![group.id],
        ..Audience::default()
    };
    let type_id = w.request_type("warehouse_only", &audience).await.unwrap();
    // A type for everybody, as before groups existed.
    w.request_type("everybody", &Audience::default())
        .await
        .unwrap();

    // The member sees it and may submit; the outsider sees only the other type and is refused.
    let offers = |codes: Vec<String>| {
        (
            codes.iter().any(|c| c == "everybody"),
            codes.iter().any(|c| c == "warehouse_only"),
        )
    };
    assert_eq!(offers(w.offered(member.user).await), (true, true));
    assert_eq!(offers(w.offered(outsider.user).await), (true, false));
    w.submit(member.user, "warehouse_only").await.unwrap();
    let refused = w.submit(outsider.user, "warehouse_only").await.unwrap_err();
    assert_eq!(
        code_of(&refused),
        (ErrorCode::Forbidden, "request_type_code", "NOT_ELIGIBLE")
    );

    // Moved into the unit, he gets it without any other step.
    w.move_to(outsider.employee, w.warehouse).await;
    assert_eq!(offers(w.offered(outsider.user).await), (true, true));

    // Where is it used; a delete is refused while it is.
    let hr = caller(w.hr);
    let c = ctx(&w.db, &hr);
    let meta = RequestMeta::default();
    let uses = groups::list_uses(&c, group.id).await.unwrap().items;
    assert_eq!(uses.len(), 1);
    assert_eq!(
        (uses[0].kind, uses[0].id, uses[0].code.as_deref()),
        (
            GroupUseKind::RequestTypeAudience,
            type_id,
            Some("warehouse_only")
        )
    );
    let refused = groups::delete(&c, &meta, group.id, 1).await.unwrap_err();
    assert_eq!(code_of(&refused), (ErrorCode::Conflict, "id", "IN_USE"));

    // Taken out of the audience: no use left, the delete passes.
    w.set_audience(type_id, &Audience::default()).await.unwrap();
    assert!(
        groups::list_uses(&c, group.id)
            .await
            .unwrap()
            .items
            .is_empty()
    );
    groups::delete(&c, &meta, group.id, 1).await.unwrap();
}

#[tokio::test]
async fn a_reader_with_limited_reach_sees_only_his_people_and_says_so() {
    let w = World::new().await;
    let shelf = w.person("SHELF", w.shelves, -1).await;
    let desk = w.person("DESK", w.office, -1).await;
    let group = w
        .create(&dynamic(
            "Both",
            GroupRules::default(),
            vec![
                named(shelf.employee, NamedMode::Include),
                named(desk.employee, NamedMode::Include),
            ],
        ))
        .await
        .unwrap();
    assert_eq!(group.member_count, Some(2));
    let warehouse_officer = member(
        w.db.migrator(),
        w.db.app_user(),
        w.tenant,
        &[("hr_officer", DataScope::OrgUnit(w.warehouse))],
    )
    .await;
    let members = w.members(warehouse_officer, group.id).await.unwrap();
    assert!(members.limited);
    assert_eq!(members.total, 1);
    assert_eq!(
        why(&members),
        vec![(shelf.employee, MemberReason::Named, None)]
    );

    // The definitions are company configuration: a reach of one unit does not read or change them.
    let officer = caller(warehouse_officer);
    let c = ctx(&w.db, &officer);
    assert_eq!(
        groups::list(&c).await.unwrap_err().code,
        ErrorCode::Forbidden
    );
    assert_eq!(
        groups::create(
            &c,
            &RequestMeta::default(),
            &dynamic("Mine", GroupRules::default(), Vec::new())
        )
        .await
        .unwrap_err()
        .code,
        ErrorCode::Forbidden
    );
    // Without any read right: refused.
    let worker = caller(shelf.user);
    assert_eq!(
        groups::members(&ctx(&w.db, &worker), group.id)
            .await
            .unwrap_err()
            .code,
        ErrorCode::Forbidden
    );
}

// --- T-0240: several managers, "under employee", company choice fields ---------------------------

impl World {
    /// Sets the direct manager as stored data, without the checks of an employment change (old data
    /// may hold a circle).
    async fn set_manager(&self, employee: Uuid, manager: Option<Uuid>) {
        let mut tx = self.db.app_user().begin_tenant(&self.tenant).await.unwrap();
        sqlx::query("UPDATE employees SET manager_id = $3 WHERE tenant_id = $1 AND id = $2")
            .bind(self.tenant.tenant_id.as_uuid())
            .bind(employee)
            .bind(manager)
            .execute(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    async fn rows(&self, table_sql: &'static str) -> i64 {
        let mut tx = self.db.app_user().begin_tenant(&self.tenant).await.unwrap();
        let count = sqlx::query_scalar(table_sql)
            .bind(self.tenant.tenant_id.as_uuid())
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        count
    }

    /// A company choice field with the choices `labels`, made by HR.
    async fn choice_field(
        &self,
        label: &str,
        category: CustomFieldCategory,
        labels: &[&str],
    ) -> CustomField {
        let hr = caller(self.hr);
        custom_fields::create(
            &ctx(&self.db, &hr),
            &RequestMeta::default(),
            &CustomFieldInput {
                field_type: CustomFieldType::MultiChoice,
                category,
                label_ar: format!("حقل {label}"),
                label_en: label.to_owned(),
                required: false,
                position: None,
                options: labels
                    .iter()
                    .map(|label| CustomFieldOptionInput {
                        id: None,
                        label_ar: format!("خيار {label}"),
                        label_en: (*label).to_owned(),
                    })
                    .collect(),
            },
        )
        .await
        .unwrap()
    }

    /// HR writes the choices `labels` of `field` for `employee`.
    async fn hold(&self, employee: Uuid, field: &CustomField, labels: &[&str]) {
        let hr = caller(self.hr);
        custom_fields::update_values(
            &ctx(&self.db, &hr),
            &RequestMeta::default(),
            employee,
            &CustomFieldValuesInput {
                values: vec![CustomFieldValueInput {
                    field_id: field.id,
                    value: Some(CustomFieldValue {
                        option_ids: Some(labels.iter().map(|l| choice(field, l)).collect()),
                        ..CustomFieldValue::default()
                    }),
                    expected_version: None,
                }],
            },
        )
        .await
        .unwrap();
    }
}

fn choice(field: &CustomField, label: &str) -> String {
    field
        .options
        .iter()
        .find(|option| option.label_en == label)
        .unwrap()
        .id
        .clone()
}

fn one_set(conditions: Vec<GroupCondition>) -> GroupRules {
    GroupRules {
        include: vec![GroupRuleSet { conditions }],
        exclude: Vec::new(),
    }
}

fn under(ids: Vec<Uuid>) -> GroupRules {
    one_set(vec![GroupCondition {
        ids,
        ..condition(GroupConditionField::UnderEmployee)
    }])
}

fn choice_rules(field: Uuid, values: Vec<String>) -> GroupRules {
    one_set(vec![GroupCondition {
        field_id: Some(field),
        values,
        ..condition(GroupConditionField::CustomField)
    }])
}

/// The ids the live preview of `rules` lists, sorted.
async fn preview_ids(c: &Ctx<'_>, rules: GroupRules) -> Vec<Uuid> {
    let members = groups::preview(
        c,
        &GroupMembershipInput {
            kind: GroupKind::Dynamic,
            rules,
            people: Vec::new(),
        },
    )
    .await
    .unwrap();
    let mut ids: Vec<Uuid> = members.items.iter().map(|m| m.employee.id).collect();
    ids.sort_unstable();
    ids
}

fn details(error: AppError) -> Vec<(String, String)> {
    let mut fields: Vec<(String, String)> = error
        .details
        .into_iter()
        .map(|d| (d.field, d.code))
        .collect();
    fields.sort();
    fields
}

fn pairs(expected: &[(&str, &str)]) -> Vec<(String, String)> {
    expected
        .iter()
        .map(|(field, code)| ((*field).to_owned(), (*code).to_owned()))
        .collect()
}

#[tokio::test]
async fn a_group_has_one_main_manager_and_checked_extra_managers() {
    let w = World::new().await;
    let other = World::company(Arc::clone(&w.db)).await;
    let main = w.person("A-MAIN", w.office, -1).await;
    let second = w.person("C-SECOND", w.office, -1).await;
    let first = w.person("B-FIRST", w.office, -1).await;
    let theirs = other.person("THEIRS", other.office, -1).await;

    // Extras without a main manager; the main manager again; a person twice; another company's.
    let mut input = dynamic("Managed", GroupRules::default(), Vec::new());
    input.extra_manager_ids = vec![first.employee];
    let error = w.create(&input).await.unwrap_err();
    assert_eq!(
        details(error),
        pairs(&[("manager_employee_id", "REQUIRED")])
    );
    input.manager_employee_id = Some(main.employee);
    input.extra_manager_ids = vec![
        main.employee,
        first.employee,
        first.employee,
        theirs.employee,
    ];
    let error = w.create(&input).await.unwrap_err();
    assert_eq!(
        details(error),
        pairs(&[
            ("extra_manager_ids[0]", "DUPLICATE"),
            ("extra_manager_ids[2]", "DUPLICATE"),
            ("extra_manager_ids[3]", "NOT_FOUND"),
        ])
    );
    input.extra_manager_ids = vec![first.employee; 11];
    let error = w.create(&input).await.unwrap_err();
    assert!(details(error).contains(&("extra_manager_ids".to_owned(), "TOO_MANY".to_owned())));

    // Saved and read back by employee code, in the detail and the list.
    input.extra_manager_ids = vec![second.employee, first.employee];
    let group = w.create(&input).await.unwrap();
    let codes = |refs: &[kernel::EmployeeRef]| -> Vec<String> {
        refs.iter().map(|r| r.employee_code.clone()).collect()
    };
    assert_eq!(group.manager.as_ref().unwrap().id, main.employee);
    assert_eq!(codes(&group.extra_managers), ["B-FIRST", "C-SECOND"]);
    let hr = caller(w.hr);
    let c = ctx(&w.db, &hr);
    let listed = groups::list(&c).await.unwrap();
    assert_eq!(
        codes(&listed.items[0].extra_managers),
        ["B-FIRST", "C-SECOND"]
    );

    // The same managers in another order change nothing; one fewer is a new version.
    let meta = RequestMeta::default();
    input.extra_manager_ids = vec![first.employee, second.employee];
    let same = groups::update(&c, &meta, group.id, 1, &input)
        .await
        .unwrap();
    assert_eq!(same.version, 1);
    input.extra_manager_ids = vec![second.employee];
    let after = groups::update(&c, &meta, group.id, 1, &input)
        .await
        .unwrap();
    assert_eq!(after.version, 2);
    assert_eq!(codes(&after.extra_managers), ["C-SECOND"]);

    // Their company never sees our managers; deleting the group deletes its managers.
    assert_eq!(
        other
            .rows("SELECT count(*) FROM employee_group_managers WHERE tenant_id <> $1")
            .await,
        0
    );
    groups::delete(&c, &meta, group.id, 2).await.unwrap();
    assert_eq!(
        w.rows("SELECT count(*) FROM employee_group_managers WHERE tenant_id = $1")
            .await,
        0
    );
}

#[tokio::test]
async fn under_employee_reaches_every_level_and_a_circle_in_old_data_ends() {
    let w = World::new().await;
    let boss = w.person("BOSS", w.office, -1).await;
    let middle = w.person("MIDDLE", w.office, -1).await;
    let low = w.person("LOW", w.warehouse, -1).await;
    let aside = w.person("ASIDE", w.warehouse, -1).await;
    w.set_manager(middle.employee, Some(boss.employee)).await;
    w.set_manager(low.employee, Some(middle.employee)).await;

    let hr = caller(w.hr);
    let c = ctx(&w.db, &hr);
    let sorted_ids = |mut ids: Vec<Uuid>| {
        ids.sort_unstable();
        ids
    };

    // Every level below the boss, not the boss himself, not the one aside.
    let group = w
        .create(&dynamic(
            "Below boss",
            under(vec![boss.employee]),
            Vec::new(),
        ))
        .await
        .unwrap();
    assert_eq!(group.member_count, Some(2));
    assert_eq!(
        preview_ids(&c, under(vec![boss.employee])).await,
        sorted_ids(vec![middle.employee, low.employee])
    );
    // AND with a unit: only the one in the warehouse.
    let mut rules = under(vec![boss.employee]);
    rules.include[0].conditions.push(GroupCondition {
        ids: vec![w.warehouse],
        ..condition(GroupConditionField::OrgUnit)
    });
    assert_eq!(preview_ids(&c, rules).await, vec![low.employee]);

    // Old data with a circle boss -> low -> middle -> boss: every walk ends, nobody is under himself.
    w.set_manager(boss.employee, Some(low.employee)).await;
    assert_eq!(
        preview_ids(&c, under(vec![boss.employee])).await,
        sorted_ids(vec![middle.employee, low.employee])
    );
    assert_eq!(
        preview_ids(&c, under(vec![low.employee])).await,
        sorted_ids(vec![boss.employee, middle.employee])
    );
    assert_eq!(
        w.members(w.hr, group.id).await.unwrap().total,
        2,
        "the saved group resolves too"
    );
    assert!(
        preview_ids(&c, under(vec![aside.employee]))
            .await
            .is_empty()
    );

    // Another company's employee is not found.
    let other = World::company(Arc::clone(&w.db)).await;
    let theirs = other.person("THEIRS", other.office, -1).await;
    let error = w
        .create(&dynamic("Theirs", under(vec![theirs.employee]), Vec::new()))
        .await
        .unwrap_err();
    assert_eq!(
        details(error),
        pairs(&[("rules.include[0].conditions[0].ids", "NOT_FOUND")])
    );
}

#[tokio::test]
async fn a_choice_field_groups_by_value_and_a_personal_one_follows_the_personal_right() {
    let w = World::new().await;
    let night = w.person("NIGHT", w.office, -1).await;
    let both = w.person("BOTH", w.office, -1).await;
    let day = w.person("DAY", w.office, -1).await;
    let shift = w
        .choice_field("Shift", CustomFieldCategory::Job, &["Night", "Day"])
        .await;
    let region = w
        .choice_field(
            "Home region",
            CustomFieldCategory::Personal,
            &["North", "South"],
        )
        .await;
    w.hold(night.employee, &shift, &["Night"]).await;
    w.hold(both.employee, &shift, &["Night", "Day"]).await;
    w.hold(day.employee, &shift, &["Day"]).await;
    w.hold(day.employee, &region, &["North"]).await;

    // Members follow the values.
    let on_night = choice_rules(shift.id, vec![choice(&shift, "Night")]);
    let group = w
        .create(&dynamic("Night shift", on_night.clone(), Vec::new()))
        .await
        .unwrap();
    assert_eq!(group.member_count, Some(2));
    let members = w.members(w.hr, group.id).await.unwrap();
    let mut ids: Vec<Uuid> = members.items.iter().map(|m| m.employee.id).collect();
    ids.sort_unstable();
    let mut expected = vec![night.employee, both.employee];
    expected.sort_unstable();
    assert_eq!(ids, expected);
    // A new value moves people in by itself.
    w.hold(day.employee, &shift, &["Night"]).await;
    assert_eq!(w.members(w.hr, group.id).await.unwrap().total, 3);

    // Not a choice field; an unknown choice; another company's field.
    let hr = caller(w.hr);
    let badge = custom_fields::create(
        &ctx(&w.db, &hr),
        &RequestMeta::default(),
        &CustomFieldInput {
            field_type: CustomFieldType::Text,
            category: CustomFieldCategory::Job,
            label_ar: "شارة".into(),
            label_en: "Badge".into(),
            required: false,
            position: None,
            options: Vec::new(),
        },
    )
    .await
    .unwrap();
    let other = World::company(Arc::clone(&w.db)).await;
    let theirs = other
        .choice_field("Shift", CustomFieldCategory::Job, &["Night"])
        .await;
    let mut rules = choice_rules(badge.id, vec!["x".into()]);
    rules.include[0].conditions.push(GroupCondition {
        field_id: Some(shift.id),
        values: vec!["no-such-choice".into()],
        ..condition(GroupConditionField::CustomField)
    });
    rules.include[0].conditions.push(GroupCondition {
        field_id: Some(theirs.id),
        values: vec![choice(&theirs, "Night")],
        ..condition(GroupConditionField::CustomField)
    });
    let error = w
        .create(&dynamic("Wrong", rules, Vec::new()))
        .await
        .unwrap_err();
    assert_eq!(
        details(error),
        pairs(&[
            ("rules.include[0].conditions[0].field_id", "NOT_ALLOWED"),
            ("rules.include[0].conditions[1].values", "NOT_FOUND"),
            ("rules.include[0].conditions[2].field_id", "NOT_FOUND"),
        ])
    );

    // A PERSONAL field: HR (with the personal right) builds and reads the group ...
    let in_north = choice_rules(region.id, vec![choice(&region, "North")]);
    let personal = w
        .create(&dynamic("North", in_north.clone(), Vec::new()))
        .await
        .unwrap();
    assert_eq!(personal.member_count, Some(1));

    // ... a clerk without it can neither build, preview nor evaluate it, and sees no count.
    let clerk = Caller {
        principal: w.hr,
        access: &FILE_ONLY,
    };
    let c = ctx(&w.db, &clerk);
    let meta = RequestMeta::default();
    let forbidden = |result: Result<(), AppError>| {
        assert_eq!(result.unwrap_err().code, ErrorCode::Forbidden);
    };
    forbidden(
        groups::create(&c, &meta, &dynamic("Mine", in_north.clone(), Vec::new()))
            .await
            .map(|_| ()),
    );
    forbidden(
        groups::update(
            &c,
            &meta,
            personal.id,
            1,
            &dynamic("North", in_north.clone(), Vec::new()),
        )
        .await
        .map(|_| ()),
    );
    forbidden(
        groups::preview(
            &c,
            &GroupMembershipInput {
                kind: GroupKind::Dynamic,
                rules: in_north,
                people: Vec::new(),
            },
        )
        .await
        .map(|_| ()),
    );
    forbidden(groups::members(&c, personal.id).await.map(|_| ()));
    assert_eq!(
        groups::get(&c, personal.id).await.unwrap().member_count,
        None
    );
    let listed = groups::list(&c).await.unwrap();
    let count_of = |id: Uuid| {
        listed
            .items
            .iter()
            .find(|g| g.id == id)
            .unwrap()
            .member_count
    };
    assert_eq!(count_of(personal.id), None);
    // A JOB field stays his: count and members.
    assert_eq!(count_of(group.id), Some(3));
    assert_eq!(groups::members(&c, group.id).await.unwrap().total, 3);
    // q593: no way around it. The employee list filtered by that group is refused like a direct
    // filter on the field; by the JOB group it works.
    let page = PageRequest::new(Some(200), None).unwrap();
    let by_group = |group: Uuid| EmployeeFilter {
        group_id: Some(group),
        ..EmployeeFilter::default()
    };
    forbidden(
        employees::list(&c, &by_group(personal.id), &page)
            .await
            .map(|_| ()),
    );
    assert_eq!(
        employees::list(&c, &by_group(group.id), &page)
            .await
            .unwrap()
            .items
            .len(),
        3
    );
    // A request-type manager without the personal right neither previews nor sets an audience
    // with that group; HR (with it) previews it.
    let type_id = w
        .request_type("personal_group", &Audience::default())
        .await
        .unwrap();
    let audience = Audience {
        group_ids: vec![personal.id],
        ..Audience::default()
    };
    let manager = Caller {
        principal: w.hr,
        access: &NO_PERSONAL,
    };
    let engine = w.engine();
    forbidden(
        approvals::designer::preview_audience(&engine, &manager, type_id, &audience)
            .await
            .map(|_| ()),
    );
    forbidden(
        approvals::config::set_audience(&engine, &manager, &meta, type_id, &audience)
            .await
            .map(|_| ()),
    );
    let seen = approvals::designer::preview_audience(&engine, &hr, type_id, &audience)
        .await
        .unwrap();
    assert_eq!(seen.count, 1);

    // Deleting needs no evaluation: allowed with the write right.
    groups::delete(&c, &meta, personal.id, 1).await.unwrap();

    // A field or a choice a group reads is neither archived nor removed (reference parity).
    let hr_ctx = ctx(&w.db, &hr);
    let used = custom_fields::delete(&hr_ctx, &meta, shift.id, shift.version)
        .await
        .unwrap_err();
    assert_eq!(
        code_of(&used),
        (ErrorCode::Conflict, "id", "FIELD_USED_BY_GROUP")
    );
    assert!(used.message.contains("Night shift"), "{}", used.message);
    let without_night = CustomFieldUpdate {
        field_type: shift.field_type,
        category: shift.category,
        label_ar: shift.label_ar.clone(),
        label_en: shift.label_en.clone(),
        required: shift.required,
        position: shift.position,
        options: shift
            .options
            .iter()
            .filter(|option| option.label_en != "Night")
            .map(|option| CustomFieldOptionInput {
                id: Some(option.id.clone()),
                label_ar: option.label_ar.clone(),
                label_en: option.label_en.clone(),
            })
            .collect(),
        expected_version: shift.version,
    };
    let used = custom_fields::update(&hr_ctx, &meta, shift.id, &without_night)
        .await
        .unwrap_err();
    assert_eq!(
        code_of(&used),
        (ErrorCode::Conflict, "options", "FIELD_USED_BY_GROUP")
    );
    // The region field: its group is gone, so it is archived (it holds a value).
    let removed = custom_fields::delete(&hr_ctx, &meta, region.id, region.version)
        .await
        .unwrap();
    assert_eq!(removed.result, CustomFieldRemoval::Archived);
}

/// T-0236 slice 6: the `employee.*` facts of a path condition are the facts a group reads, by the
/// same rules, under exactly the names of the approvals catalogue; somebody who left still has them.
#[tokio::test]
async fn the_condition_facts_of_an_employee_are_those_of_the_catalogue() {
    use approvals::org::OrgDirectory;
    let w = World::new().await;
    let boss = w.person("BOSS", w.warehouse, -1).await;
    let trainee = w.person("TRAINEE", w.shelves, 30).await;
    w.set_manager(trainee.employee, Some(boss.employee)).await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let today: chrono::NaiveDate =
        sqlx::query_scalar("SELECT (now() AT TIME ZONE 'Asia/Riyadh')::date")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    let facts = PeopleDirectory
        .facts(&mut tx, trainee.employee, today)
        .await
        .unwrap();
    let known: Vec<&str> = approvals::fact_catalog::EMPLOYEE_FACTS
        .iter()
        .map(|fact| fact.key)
        .collect();
    for key in facts.keys() {
        assert!(
            known.contains(&key.as_str()),
            "{key} is not in the catalogue"
        );
    }
    assert_eq!(facts["legal_entity_id"], w.legal_entity.to_string());
    assert_eq!(facts["org_unit_id"], w.shelves.to_string());
    assert_eq!(facts["manager_id"], boss.employee.to_string());
    assert_eq!(facts["contract_type"], "INDEFINITE");
    assert_eq!(facts["in_probation"], true);
    let months = approvals::audience::full_months(
        chrono::NaiveDate::from_ymd_opt(2020, 1, 1).unwrap(),
        today,
    );
    assert_eq!(facts["service_months"], months);
    // The list facts: his unit with the units above it, and the line above him.
    let units = facts["org_unit_ids"].as_array().unwrap();
    assert_eq!(units.len(), 3);
    assert_eq!(
        (&units[0], &units[1]),
        (
            &json!(w.shelves.to_string()),
            &json!(w.warehouse.to_string())
        )
    );
    assert_eq!(
        facts["manager_ids_above"],
        json!([boss.employee.to_string()])
    );
    // Not held: no work location, no position.
    assert!(!facts.contains_key("work_location_id") && !facts.contains_key("position_id"));
    // Past probation; and the day after the last day of probation it has ended.
    let senior = PeopleDirectory
        .facts(&mut tx, boss.employee, today)
        .await
        .unwrap();
    assert_eq!(senior["in_probation"], false);
    assert!(!senior.contains_key("manager_id"));
    assert_eq!(senior["manager_ids_above"], json!([]));
    let later = PeopleDirectory
        .facts(
            &mut tx,
            trainee.employee,
            today + chrono::TimeDelta::days(31),
        )
        .await
        .unwrap();
    assert_eq!(later["in_probation"], false);
    // Somebody who has left keeps his facts (a request about him still finds its path).
    sqlx::query("UPDATE employees SET status = 'INACTIVE', end_date = CURRENT_DATE WHERE tenant_id = $1 AND id = $2")
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(trainee.employee)
        .execute(&mut *tx)
        .await
        .unwrap();
    let left = PeopleDirectory
        .facts(&mut tx, trainee.employee, today)
        .await
        .unwrap();
    assert_eq!(left["org_unit_id"], w.shelves.to_string());
    // Nobody of this company: no fact.
    let nobody = PeopleDirectory
        .facts(&mut tx, Uuid::now_v7(), today)
        .await
        .unwrap();
    assert!(nobody.is_empty());
}

/// T-0236 slice 6 (A2b): a path whose condition asks for a group is chosen for the members of the
/// real group, by the group's own resolver; the path is a use of the group, so it is not deleted.
#[tokio::test]
async fn a_path_chosen_by_group_follows_the_members_and_holds_the_group() {
    let w = World::new().await;
    let picker = w.person("PICKER", w.shelves, -1).await;
    let clerk = w.person("CLERK", w.office, -1).await;
    let group = w
        .create(&dynamic(
            "Warehouse",
            one_set(vec![GroupCondition {
                ids: vec![w.warehouse],
                ..condition(GroupConditionField::OrgUnit)
            }]),
            Vec::new(),
        ))
        .await
        .unwrap();
    let type_id = w
        .request_type("by_group", &Audience::default())
        .await
        .unwrap();
    let engine = w.engine();
    let hr = caller(w.hr);
    let meta = RequestMeta::default();
    let step = |role: &str| StepSpec {
        actor: StepActor::Role,
        membership_id: None,
        role_code: Some(role.into()),
        manager_level: None,
        sla_days: 0,
        on_timeout: OnTimeout::Escalate,
        if_no_actor: None,
        reassign_to_membership_id: None,
    };
    let path = |condition: serde_json::Value| ChainInput {
        after_actions: None,
        name: "Warehouse path".into(),
        priority: 10,
        condition: Some(condition),
        steps: vec![step("hr_admin")],
        active: true,
    };
    let by_group =
        json!({"field": "employee.group_ids", "op": "has_any", "value": [group.id.to_string()]});
    let chain = approvals::config::create_chain(&engine, &hr, &meta, type_id, &path(by_group))
        .await
        .unwrap();
    let dry = async |who: Principal| {
        approvals::designer::dry_run(
            &engine,
            &caller(who),
            &approvals::designer::DryRunInput {
                request_type_id: type_id,
                subject_employee_id: None,
                answers: None,
                use_draft: false,
            },
        )
        .await
        .unwrap()
        .chain_id
    };
    assert_eq!(dry(picker.user).await, Some(chain.id));
    assert_ne!(dry(clerk.user).await, Some(chain.id));
    // "In the warehouse or below it" without a group gives the same answer.
    let by_unit = json!({"field": "employee.org_unit_ids", "op": "has_any", "value": [w.warehouse.to_string()]});
    let unit_chain = approvals::config::update_chain(
        &engine,
        &hr,
        &meta,
        chain.id,
        None,
        &ChainInput {
            after_actions: None,
            priority: 11,
            ..path(by_unit)
        },
    )
    .await
    .unwrap();
    assert_eq!(dry(picker.user).await, Some(unit_chain.id));
    assert_ne!(dry(clerk.user).await, Some(unit_chain.id));
    // Moved to the office: the next request no longer takes the path.
    w.move_to(picker.employee, w.office).await;
    assert_ne!(dry(picker.user).await, Some(unit_chain.id));

    // Back on the group: the path is a use of the group, and the group is not deleted while it is.
    let by_group =
        json!({"field": "employee.group_ids", "op": "has_none", "value": [group.id.to_string()]});
    approvals::config::update_chain(&engine, &hr, &meta, chain.id, None, &path(by_group))
        .await
        .unwrap();
    assert_eq!(dry(picker.user).await, Some(chain.id));
    let c = ctx(&w.db, &hr);
    let uses = groups::list_uses(&c, group.id).await.unwrap().items;
    assert_eq!(uses.len(), 1);
    assert_eq!(
        (uses[0].kind, uses[0].id, uses[0].code.as_deref()),
        (
            GroupUseKind::ApprovalPathCondition,
            type_id,
            Some("by_group")
        )
    );
    let refused = groups::delete(&c, &meta, group.id, 1).await.unwrap_err();
    assert_eq!(code_of(&refused), (ErrorCode::Conflict, "id", "IN_USE"));
    // A group of another company (or none): refused on save.
    let error = approvals::config::create_chain(
        &engine,
        &hr,
        &meta,
        type_id,
        &ChainInput {
after_actions: None,
            priority: 12,
            ..path(json!({"field": "employee.group_ids", "op": "has_any", "value": [Uuid::now_v7().to_string()]}))
        },
    )
    .await
    .unwrap_err();
    assert_eq!(
        code_of(&error),
        (ErrorCode::ValidationFailed, "condition", "GROUP_NOT_FOUND")
    );
}
