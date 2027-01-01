//! T-0280 S4c, migration 0137: the loan policy and the types of loan with a value per legal entity, against a real PostgreSQL.
//! Synthetic data only. The senior works in `w.entity`: basic 10,000.00, full 13,000.00.

use super::*;
use kernel::AppError;
use loans::entity_policy::{self, LoanEntityPolicyInput, LoanScopePolicy, LoanWageBasis};
use loans::types::{
    self, LoanPayoutWay, LoanType, LoanTypeEntityInput, LoanTypePatch, LoanTypeScope,
};

#[track_caller]
fn refused<T: std::fmt::Debug>(
    result: Result<T, AppError>,
    status: ErrorCode,
    field: &str,
    wanted: &str,
) {
    let error = result.unwrap_err();
    assert_eq!(
        (error.code, error.details[0].field.as_str(), code(&error)),
        (status, field, wanted)
    );
}

async fn run(w: &World, sql: &'static str, id: Uuid, other: Option<Uuid>) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(sql)
        .bind(id)
        .bind(other)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

async fn second_entity(w: &World) -> Uuid {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'فرع', 'Branch') RETURNING id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

async fn company(w: &World, key: &str, value_type: &str, value: serde_json::Value) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO tenant_settings (tenant_id, key, value_type, value) VALUES ($1, $2, $3, $4)",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(key)
    .bind(value_type)
    .bind(value)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

async fn policy(w: &World, who: &Principal, entity: Option<Uuid>) -> LoanScopePolicy {
    entity_policy::get(&w.loans, &caller(who), entity)
        .await
        .unwrap()
}

async fn state(
    w: &World,
    who: &Principal,
    entity: Uuid,
    input: LoanEntityPolicyInput,
) -> Result<LoanScopePolicy, AppError> {
    entity_policy::set(&w.loans, &caller(who), &meta(), entity, &input).await
}

async fn first_type(w: &World, who: &Principal, entity: Option<Uuid>) -> LoanType {
    let found = types::list(&w.loans, &caller(who), of_entity(entity)).await;
    found.unwrap().items.into_iter().next().unwrap()
}

fn of_entity(legal_entity_id: Option<Uuid>) -> LoanTypeScope {
    LoanTypeScope {
        legal_entity_id,
        employee_id: None,
    }
}

fn of_employee(id: Uuid) -> LoanTypeScope {
    LoanTypeScope {
        legal_entity_id: None,
        employee_id: Some(id),
    }
}

/// The entity whose types are read, and whether the number of loans is shown.
async fn types_read(
    w: &World,
    who: &Principal,
    scope: LoanTypeScope,
) -> Result<(Option<Uuid>, bool), ErrorCode> {
    let found = types::list(&w.loans, &caller(who), scope).await;
    let found = found.map_err(|error| error.code)?;
    let first = &found.items[0];
    let entity = first.of_entity.map(|own| own.legal_entity_id);
    Ok((entity, first.loan_count.is_some()))
}

/// Somebody who works in `entity` and is the manager of the senior.
async fn manager_of_senior(w: &World, who: &Principal, entity: Uuid) -> Uuid {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
         family_name_en, nationality, gender, hire_date, legal_entity_id) \
         VALUES ($1, 'LN09', 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', DATE '2020-01-01', $2) \
         RETURNING id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(entity)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    people::directory::seed_user_link(&mut tx, id, who.membership_id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let managed = "UPDATE employees SET manager_id = $2 WHERE id = $1";
    run(w, managed, w.senior, Some(id)).await;
    id
}

async fn state_type(
    w: &World,
    who: &Principal,
    (id, entity): (Uuid, Uuid),
    input: LoanTypeEntityInput,
) -> Result<LoanType, AppError> {
    types::set_of_entity(&w.loans, &caller(who), &meta(), id, entity, &input).await
}

async fn ask(w: &World, principal: i64) -> Result<Loan, AppError> {
    let wanted = input(None, principal, 20, "2027-01");
    loans::loans::request(&w.loans, &caller(&w.staff), &meta(), &wanted).await
}

fn versioned(expected_version: i32) -> LoanEntityPolicyInput {
    LoanEntityPolicyInput {
        expected_version,
        ..Default::default()
    }
}

#[tokio::test]
async fn an_entity_wins_over_the_company_and_follows_it_where_it_states_nothing() {
    let w = world().await;
    let branch = second_entity(&w).await;
    // Never edited: the company's, here without a limit.
    let found = policy(&w, &w.hr, Some(w.entity)).await;
    assert_eq!((found.max_wage_multiple, found.version), (0, Some(0)));
    assert!(found.max_wage_multiple_inherited && found.wage_basis_inherited);
    assert!(found.one_active_inherited && found.may_change);
    company(&w, "loans.max_wage_multiple", "integer", 2.into()).await;
    let found = policy(&w, &w.hr, Some(w.entity)).await;
    assert_eq!(found.max_wage_multiple, 2);
    let own = policy(&w, &w.hr, None).await;
    assert_eq!((own.max_wage_multiple, own.version), (2, None));
    assert!(!own.max_wage_multiple_inherited);

    // Two full wages are 26,000.00; one basic wage is 10,000.00.
    let set = LoanEntityPolicyInput {
        max_wage_multiple: Some(1),
        wage_basis: Some(LoanWageBasis::BasicWage),
        ..versioned(0)
    };
    let after = state(&w, &w.hr, w.entity, set).await.unwrap();
    assert_eq!((after.max_wage_multiple, after.version), (1, Some(1)));
    assert_eq!(after.wage_basis, LoanWageBasis::BasicWage);
    assert!(!after.wage_basis_inherited && after.one_active_inherited);
    assert_eq!(policy(&w, &w.hr, Some(branch)).await.max_wage_multiple, 2);
    refused(
        ask(&w, 1_000_001).await,
        ErrorCode::ValidationFailed,
        "principal",
        "ABOVE_MAX",
    );
    ask(&w, 1_000_000).await.unwrap();

    // One active loan, in this entity only: the company allows several.
    let set = LoanEntityPolicyInput {
        one_active: Some(true),
        ..versioned(1)
    };
    let after = state(&w, &w.hr, w.entity, set).await.unwrap();
    assert_eq!((after.max_wage_multiple, after.version), (2, Some(2)));
    refused(
        ask(&w, 100_000).await,
        ErrorCode::Conflict,
        "eligibility",
        "ONE_ACTIVE",
    );
    // He moves: the other entity follows the company, so he may ask again.
    let moved = "UPDATE employees SET legal_entity_id = $2 WHERE id = $1";
    run(&w, moved, w.senior, Some(branch)).await;
    ask(&w, 100_000).await.unwrap();
    w.db.drop_database().await;
}

#[tokio::test]
async fn the_range_and_the_version_are_held() {
    let w = world().await;
    for wages in [0, 26, -1] {
        let set = LoanEntityPolicyInput {
            max_wage_multiple: Some(wages),
            ..versioned(0)
        };
        refused(
            state(&w, &w.hr, w.entity, set).await,
            ErrorCode::ValidationFailed,
            "max_wage_multiple",
            "OUT_OF_RANGE",
        );
    }
    let set = LoanEntityPolicyInput {
        max_wage_multiple: Some(25),
        ..versioned(0)
    };
    state(&w, &w.hr, w.entity, set).await.unwrap();
    let stale = state(&w, &w.owner, w.entity, set).await;
    refused(
        stale,
        ErrorCode::Conflict,
        "expected_version",
        "STALE_VERSION",
    );
    // The same again is no change; nothing stated again is the company's.
    let same = LoanEntityPolicyInput {
        expected_version: 1,
        ..set
    };
    let read = state(&w, &w.hr, w.entity, same).await.unwrap();
    assert_eq!(read.version, Some(1));
    let listed = async || {
        let found = entity_policy::entities(&w.loans, &caller(&w.hr)).await;
        found.unwrap().items[0].edited
    };
    assert!(listed().await);
    let read = state(&w, &w.hr, w.entity, versioned(1)).await.unwrap();
    assert!(read.max_wage_multiple_inherited && read.version == Some(2));
    assert!(!listed().await);

    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE action = 'loans.entity_policy.update'",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(audited, 2);
    tx.rollback().await.unwrap();
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_type_has_its_own_switch_and_ways_in_an_entity() {
    use LoanPayoutWay::{InRun, Outside};
    let w = world().await;
    let branch = second_entity(&w).await;
    let loan = first_type(&w, &w.hr, None).await;
    assert!(loan.of_entity.is_none());
    let here = (loan.id, w.entity);
    let waiting = ask(&w, 100_000).await.unwrap();
    assert_eq!(waiting.payout_ways, [Outside]);

    for (ways, default, field, code) in [
        (Some(vec![]), None, "payout_ways", "REQUIRED"),
        (None, Some(InRun), "default_payout", "NOT_ALLOWED"),
        (
            Some(vec![InRun]),
            Some(Outside),
            "default_payout",
            "NOT_ALLOWED",
        ),
    ] {
        let set = LoanTypeEntityInput {
            payout_ways: ways,
            default_payout: default,
            ..Default::default()
        };
        let result = state_type(&w, &w.hr, here, set).await;
        refused(result, ErrorCode::ValidationFailed, field, code);
    }
    let set = LoanTypeEntityInput {
        payout_ways: Some(vec![Outside, InRun]),
        default_payout: Some(InRun),
        ..Default::default()
    };
    let after = state_type(&w, &w.hr, here, set.clone()).await.unwrap();
    assert_eq!(after.payout_ways, [InRun, Outside]);
    assert_eq!(after.default_payout, InRun);
    let own = after.of_entity.unwrap();
    assert!(own.switch_inherited && !own.payout_inherited && own.version == 1);
    assert_eq!(
        after.version, loan.version,
        "the company's type is not touched"
    );
    let stale = state_type(&w, &w.hr, here, set).await;
    refused(
        stale,
        ErrorCode::Conflict,
        "expected_version",
        "STALE_VERSION",
    );
    // The company and the other entity keep today's way.
    assert_eq!(first_type(&w, &w.hr, None).await.payout_ways, [Outside]);
    let there = first_type(&w, &w.hr, Some(branch)).await;
    assert_eq!(there.payout_ways, [Outside]);

    // The loan of before keeps its way and could change it now; a new one starts with the entity's default.
    let read = loans::loans::get(&w.loans, &caller(&w.hr), waiting.id)
        .await
        .unwrap();
    assert_eq!(read.payout_way, Outside);
    assert_eq!(read.payout_ways, [InRun, Outside]);
    let started = ask(&w, 100_000).await.unwrap();
    assert_eq!(started.payout_way, InRun);
    // He moves: the loan keeps its way, which the other entity does not offer.
    let moved = "UPDATE employees SET legal_entity_id = $2 WHERE id = $1";
    run(&w, moved, w.senior, Some(branch)).await;
    let read = loans::loans::get(&w.loans, &caller(&w.hr), started.id)
        .await
        .unwrap();
    assert_eq!(read.payout_way, InRun);
    assert_eq!(read.payout_ways, [InRun, Outside]);
    assert_eq!(read.installments, started.installments);
    run(&w, moved, w.senior, Some(w.entity)).await;

    // Off here only. The employee sees the list of his own entity.
    let stop = LoanTypeEntityInput {
        expected_version: 1,
        stopped: Some(true),
        ..Default::default()
    };
    let after = state_type(&w, &w.hr, here, stop).await.unwrap();
    assert!(!after.offered && after.stopped_at.is_some());
    assert_eq!(after.payout_ways, [Outside], "stated nothing of it again");
    let seen = first_type(&w, &w.staff, None).await;
    assert_eq!(seen.of_entity.unwrap().legal_entity_id, w.entity);
    assert!(!seen.offered && seen.loan_count.is_none());
    refused(
        ask(&w, 100_000).await,
        ErrorCode::Conflict,
        "loan_type_id",
        "TYPE_STOPPED",
    );
    // Off in the company, in use here.
    let patch = LoanTypePatch {
        expected_version: loan.version,
        stopped: Some(true),
        ..Default::default()
    };
    types::update(&w.loans, &caller(&w.hr), &meta(), loan.id, &patch)
        .await
        .unwrap();
    let keep = LoanTypeEntityInput {
        expected_version: 2,
        stopped: Some(false),
        ..Default::default()
    };
    assert!(state_type(&w, &w.hr, here, keep).await.unwrap().offered);
    assert!(!first_type(&w, &w.hr, Some(branch)).await.offered);
    ask(&w, 100_000).await.unwrap();
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_right_for_one_entity_reaches_that_entity_only() {
    let w = world().await;
    let branch = second_entity(&w).await;
    let scope = [("hr_admin", DataScope::LegalEntity(branch))];
    let (migrator, app) = (w.db.migrator(), w.db.app_user());
    let manager = member(migrator, app, w.tenant, &scope).await;
    let picker = async |who: &Principal| {
        let found = entity_policy::entities(&w.loans, &caller(who)).await;
        found.map(|found| {
            let ids: Vec<Uuid> = found.items.iter().map(|one| one.id).collect();
            (ids, found.reads_company)
        })
    };
    assert_eq!(picker(&manager).await.unwrap(), (vec![branch], false));
    let (all, company) = picker(&w.hr).await.unwrap();
    assert!(all.len() == 2 && company);
    let set = LoanEntityPolicyInput {
        max_wage_multiple: Some(3),
        ..versioned(0)
    };
    let loan = first_type(&w, &w.hr, None).await.id;
    let off = || LoanTypeEntityInput {
        stopped: Some(true),
        ..Default::default()
    };
    assert!(policy(&w, &manager, Some(branch)).await.may_change);
    state(&w, &manager, branch, set).await.unwrap();
    let after = state_type(&w, &manager, (loan, branch), off())
        .await
        .unwrap();
    assert!(after.loan_count.is_none(), "it counts the whole company");
    for entity in [None, Some(w.entity)] {
        let found = entity_policy::get(&w.loans, &caller(&manager), entity).await;
        assert_eq!(found.unwrap_err().code, ErrorCode::Forbidden);
    }
    for who in [&manager, &w.staff] {
        let changed = state(&w, who, w.entity, set).await;
        assert_eq!(changed.unwrap_err().code, ErrorCode::Forbidden);
        let changed = state_type(&w, who, (loan, w.entity), off()).await;
        assert_eq!(changed.unwrap_err().code, ErrorCode::Forbidden);
    }
    // The company's type is not his.
    let patch = LoanTypePatch {
        expected_version: 1,
        stopped: Some(true),
        ..Default::default()
    };
    let changed = types::update(&w.loans, &caller(&manager), &meta(), loan, &patch).await;
    assert_eq!(changed.unwrap_err().code, ErrorCode::Forbidden);
    assert_eq!(
        picker(&w.staff).await.unwrap_err().code,
        ErrorCode::Forbidden
    );
    // An employee reads his own entity's list, no other.
    let refused = Err(ErrorCode::Forbidden);
    let read = async |who: &Principal, scope| types_read(&w, who, scope).await;
    assert_eq!(read(&w.staff, of_entity(Some(branch))).await, refused);
    let own = Ok((Some(w.entity), false));
    assert_eq!(read(&w.staff, of_entity(Some(w.entity))).await, own);
    assert_eq!(read(&w.staff, of_employee(w.senior)).await, own);

    // HR of the branch, and a line manager who works in the branch and may ask for his team, one of whom works elsewhere.
    let scope = [("hr_officer", DataScope::LegalEntity(branch))];
    let branch_hr = member(migrator, app, w.tenant, &scope).await;
    let scope = [("hr_officer", DataScope::Team)];
    let line = member(migrator, app, w.tenant, &scope).await;
    let line_employee = manager_of_senior(&w, &line, branch).await;
    let there = Ok((Some(branch), false));
    for who in [&manager, &branch_hr, &line] {
        assert_eq!(read(who, of_entity(Some(branch))).await, there);
        assert_eq!(read(who, of_entity(Some(w.entity))).await, refused);
    }
    for who in [&manager, &branch_hr] {
        assert_eq!(read(who, of_employee(line_employee)).await, there);
        assert_eq!(read(who, of_employee(w.senior)).await, refused);
    }
    assert_eq!(read(&line, of_employee(w.senior)).await, own);
    assert_eq!(read(&w.staff, of_employee(line_employee)).await, refused);
    // HR of the company reads each, with the number of loans.
    let counted = Ok((Some(w.entity), true));
    assert_eq!(read(&w.hr, of_employee(w.senior)).await, counted);
    assert_eq!(read(&w.hr, of_entity(Some(w.entity))).await, counted);
    assert_eq!(read(&w.hr, of_entity(None)).await, Ok((None, true)));
    let both = LoanTypeScope {
        legal_entity_id: Some(branch),
        employee_id: Some(w.senior),
    };
    let both = read(&w.hr, both).await;
    assert_eq!(both, Err(ErrorCode::ValidationFailed));

    // Another company finds neither the entity nor the type.
    let other = tenant_with_roles(migrator, app, &REGISTRY).await;
    let stranger = member_with_role(migrator, app, other, DefaultRole::Owner).await;
    let found = entity_policy::get(&w.loans, &caller(&stranger), Some(branch)).await;
    assert_eq!(found.unwrap_err().code, ErrorCode::NotFound);
    let changed = state(&w, &stranger, branch, set).await;
    assert_eq!(changed.unwrap_err().code, ErrorCode::NotFound);
    let changed = state_type(&w, &stranger, (loan, branch), off()).await;
    assert_eq!(changed.unwrap_err().code, ErrorCode::NotFound);
    w.db.drop_database().await;
}

/// A type nobody used is deleted with what the entities stated of it.
#[tokio::test]
async fn a_deleted_type_takes_the_entity_values_along() {
    let w = world().await;
    let wanted = types::LoanTypeInput {
        kind: None,
        name_ar: "سلفة سيارة".into(),
        name_en: "Car loan".into(),
        description: None,
        payout_ways: None,
        default_payout: None,
    };
    let by = caller(&w.hr);
    let car = types::create(&w.loans, &by, &meta(), &wanted)
        .await
        .unwrap();
    let off = LoanTypeEntityInput {
        stopped: Some(true),
        ..Default::default()
    };
    state_type(&w, &w.hr, (car.id, w.entity), off)
        .await
        .unwrap();
    types::delete(&w.loans, &by, &meta(), car.id, car.version)
        .await
        .unwrap();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM loan_type_entities")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(left, 0);
    tx.rollback().await.unwrap();
    w.db.drop_database().await;
}
