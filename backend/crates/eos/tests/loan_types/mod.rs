//! T-0279 S4, migration 0130: the company's own types of loan against a real PostgreSQL: the ready ones, adding, changing,
//! switching off, deleting; the rule a type keeps through a rename; rights, audit, isolation; the wage basis of the cap; and the
//! migration, which changes no loan. Synthetic data only.

use super::*;
use kernel::AppError;
use kernel::PageRequest;
use loans::types::{
    self, LoanPayoutWay, LoanType, LoanTypeInput, LoanTypeList, LoanTypePatch, LoanTypeRef,
};

fn new_type(name_ar: &str, name_en: &str) -> LoanTypeInput {
    LoanTypeInput {
        kind: None,
        name_ar: name_ar.into(),
        name_en: name_en.into(),
        description: None,
        payout_ways: None,
        default_payout: None,
    }
}

/// A type whose loans are paid by hand, like those of the ready types.
fn by_hand(name_ar: &str, name_en: &str) -> LoanTypeInput {
    LoanTypeInput {
        payout_ways: Some(vec![LoanPayoutWay::Outside]),
        ..new_type(name_ar, name_en)
    }
}

async fn create(w: &World, input: &LoanTypeInput) -> Result<LoanType, AppError> {
    types::create(&w.loans, &caller(&w.hr), &meta(), input).await
}

async fn change(w: &World, item: &LoanType, patch: LoanTypePatch) -> Result<LoanType, AppError> {
    let patch = LoanTypePatch {
        expected_version: item.version,
        ..patch
    };
    types::update(&w.loans, &caller(&w.hr), &meta(), item.id, &patch).await
}

async fn delete(w: &World, item: &LoanType) -> Result<(), AppError> {
    types::delete(&w.loans, &caller(&w.hr), &meta(), item.id, item.version).await
}

async fn list(w: &World, who: &Principal) -> Result<LoanTypeList, AppError> {
    types::list(&w.loans, &caller(who), Default::default()).await
}

async fn read(w: &World, id: Uuid) -> LoanType {
    let found = list(w, &w.hr).await.unwrap().items;
    found.into_iter().find(|item| item.id == id).unwrap()
}

fn off(stopped: bool) -> LoanTypePatch {
    LoanTypePatch {
        stopped: Some(stopped),
        ..Default::default()
    }
}

fn of_type(item: &LoanType, principal: i64, count: i32, first: &str) -> LoanInput {
    LoanInput {
        kind: item.kind,
        loan_type_id: Some(item.id),
        ..input(None, principal, count, first)
    }
}

async fn ask(w: &World, wanted: &LoanInput) -> Result<Loan, AppError> {
    loans::loans::request(&w.loans, &caller(&w.staff), &meta(), wanted).await
}

async fn set(w: &World, key: &str, value_type: &str, value: serde_json::Value) {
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

#[tokio::test]
async fn every_company_has_the_ready_types_and_adds_its_own() {
    let w = world().await;
    let found = list(&w, &w.hr).await.unwrap();
    assert!(found.may_change);
    let ready: Vec<_> = found
        .items
        .iter()
        .map(|i| (i.kind, i.ready, i.name_ar.as_str(), i.name_en.as_str()))
        .collect();
    assert_eq!(
        ready,
        [
            (LoanKind::Loan, true, "سلفة", "Loan"),
            (LoanKind::Advance, true, "سلفة على الراتب", "Salary advance"),
        ]
    );
    // Today's way for the ready ones.
    for item in &found.items {
        assert_eq!(item.payout_ways, [LoanPayoutWay::Outside]);
        assert_eq!(item.default_payout, LoanPayoutWay::Outside);
        assert_eq!((item.offered, item.loan_count), (true, Some(0)));
    }

    let input = LoanTypeInput {
        description: Some("  لشراء سيارة ".into()),
        ..new_type(" سلفة  سيارة ", "Car loan")
    };
    let made = create(&w, &input).await.unwrap();
    assert_eq!(
        (made.kind, made.ready, made.name_ar.as_str(), made.version),
        (LoanKind::Loan, false, "سلفة سيارة", 1)
    );
    assert_eq!(made.description.as_deref(), Some("لشراء سيارة"));
    assert_eq!(made.payout_ways, [LoanPayoutWay::InRun]);
    assert_eq!(made.default_payout, LoanPayoutWay::InRun);
    assert!(made.offered && made.stopped_at.is_none());

    // The ways: another default, then only that one; the default is never a way that is not allowed.
    let both = LoanTypePatch {
        payout_ways: Some(vec![LoanPayoutWay::Outside, LoanPayoutWay::InRun]),
        default_payout: Some(LoanPayoutWay::Outside),
        ..Default::default()
    };
    let changed = change(&w, &made, both).await.unwrap();
    assert_eq!(
        changed.payout_ways,
        [LoanPayoutWay::InRun, LoanPayoutWay::Outside]
    );
    let only_in_run = || LoanTypePatch {
        payout_ways: Some(vec![LoanPayoutWay::InRun]),
        ..Default::default()
    };
    refused(
        change(&w, &changed, only_in_run()).await,
        ErrorCode::ValidationFailed,
        "default_payout",
        "NOT_ALLOWED",
    );
    // Nothing differs: nothing is written.
    let same = change(&w, &changed, LoanTypePatch::default())
        .await
        .unwrap();
    assert_eq!(same, changed);

    // Names: of this company only once, also of a ready or a stopped type; a type keeps its own.
    for (ar, en, field) in [
        ("سلفة", "Another", "name_ar"),
        ("أخرى", "car LOAN", "name_en"),
    ] {
        refused(
            create(&w, &new_type(ar, en)).await,
            ErrorCode::Conflict,
            field,
            "NAME_TAKEN",
        );
    }
    let described = LoanTypePatch {
        name_ar: Some(changed.name_ar.clone()),
        description: Some(String::new()),
        ..Default::default()
    };
    let changed = change(&w, &changed, described).await.unwrap();
    assert_eq!(changed.description, None);
    refused(
        change(&w, &made, off(true)).await,
        ErrorCode::Conflict,
        "expected_version",
        "STALE_VERSION",
    );
    refused(
        delete(&w, &made).await,
        ErrorCode::Conflict,
        "expected_version",
        "STALE_VERSION",
    );

    // Nobody used it: it goes. A ready one never does.
    delete(&w, &changed).await.unwrap();
    assert_eq!(list(&w, &w.hr).await.unwrap().items.len(), 2);
    refused(
        delete(&w, &found.items[0]).await,
        ErrorCode::Conflict,
        "loan_type_id",
        "READY_TYPE",
    );

    // Each change with the old and the new value; the refused ones and the empty one left nothing.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let rows: Vec<(String, Uuid, serde_json::Value)> = sqlx::query_as(
        "SELECT action, entity_id, jsonb_build_object('before', before_data, 'after', after_data) FROM audit_events \
         WHERE action LIKE 'loans.type.%' ORDER BY occurred_at",
    )
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    drop(tx);
    let actions: Vec<&str> = rows.iter().map(|row| row.0.as_str()).collect();
    let (create, update) = ("loans.type.create", "loans.type.update");
    assert_eq!(actions, [create, update, update, "loans.type.delete"]);
    assert!(rows.iter().all(|row| row.1 == made.id));
    assert_eq!(rows[1].2["before"]["default_payout"], "IN_RUN");
    assert_eq!(rows[1].2["after"]["default_payout"], "OUTSIDE");
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_type_keeps_its_rule_and_its_loans_through_a_rename() {
    let w = world().await;
    let advance = LoanTypeInput {
        kind: Some(LoanKind::Advance),
        ..by_hand("سلفة عاجلة", "Urgent advance")
    };
    let urgent = create(&w, &advance).await.unwrap();
    let car = create(&w, &by_hand("سلفة سيارة", "Car loan"))
        .await
        .unwrap();

    // The kind sent with it is the type's own; a type of nobody is refused.
    let mixed = LoanInput {
        kind: LoanKind::Loan,
        ..of_type(&urgent, 20_000, 1, "2026-12")
    };
    refused(
        ask(&w, &mixed).await,
        ErrorCode::ValidationFailed,
        "kind",
        "OTHER_KIND",
    );
    let unknown = LoanInput {
        loan_type_id: Some(Uuid::now_v7()),
        ..input(None, 20_000, 1, "2026-12")
    };
    refused(
        ask(&w, &unknown).await,
        ErrorCode::ValidationFailed,
        "loan_type_id",
        "NOT_FOUND",
    );

    let mut loans = Vec::new();
    for wanted in [
        of_type(&urgent, 20_000, 1, "2026-12"),
        of_type(&car, 30_000, 1, "2026-12"),
        // Without a type: the ready one, as before.
        input(None, 10_000, 1, "2026-12"),
    ] {
        let loan = approved(&w, &w.staff, &wanted).await;
        loans.push(pay(&w, loan.id).await.unwrap());
    }
    let name = |loan: &Loan| loan.loan_type.clone().unwrap().name_ar;
    assert_eq!(
        loans.iter().map(name).collect::<Vec<_>>(),
        ["سلفة عاجلة", "سلفة سيارة", "سلفة"]
    );
    assert_eq!(read(&w, car.id).await.loan_count, Some(1));

    // The line of the payslip follows the rule, before and after the rename.
    let run = calculated_run(&w, "2026-12").await;
    let lines = async || {
        (
            payslip_line(&w, run, w.senior, "ADVANCE_RECOVERY").await,
            payslip_line(&w, run, w.senior, "LOAN_INSTALLMENT").await,
        )
    };
    assert_eq!(lines().await, (Some(20_000), Some(40_000)));
    let renamed = LoanTypePatch {
        name_ar: Some("قرض شخصي".into()),
        name_en: Some("Personal loan".into()),
        ..Default::default()
    };
    let urgent = change(&w, &urgent, renamed).await.unwrap();
    assert_eq!(urgent.kind, LoanKind::Advance);
    payroll::runs::calculate_run(&w.payroll, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
    assert_eq!(lines().await, (Some(20_000), Some(40_000)));

    // The loan shows the new name and is otherwise the same.
    let read_loan = async |id| {
        loans::loans::get(&w.loans, &caller(&w.staff), id)
            .await
            .unwrap()
    };
    let now = read_loan(loans[0].id).await;
    assert_eq!(name(&now), "قرض شخصي");
    assert_eq!(
        (now.principal, now.kind, now.created_at),
        (loans[0].principal, loans[0].kind, loans[0].created_at)
    );

    // Lists and totals by type.
    let only = LoanFilter {
        loan_type_id: Some(car.id),
        ..LoanFilter::default()
    };
    let page = PageRequest::new(None, None).unwrap();
    let by = caller(&w.hr);
    let found = loans::loans::list(&w.loans, &by, only, &page)
        .await
        .unwrap();
    assert_eq!(
        found.items.iter().map(|l| l.id).collect::<Vec<_>>(),
        [loans[1].id]
    );
    let total = loans::loans::summary(&w.loans, &by, only).await.unwrap();
    assert_eq!((total.count, total.principal_total.halalas()), (1, 30_000));
    let other = loans::loans::preview(&w.loans, &caller(&w.staff), &input(None, 100, 1, "2027-01"))
        .await
        .unwrap()
        .other_active;
    let other: Vec<Option<LoanTypeRef>> = other.into_iter().map(|one| one.loan_type).collect();
    assert_eq!(other.len(), 3);
    assert!(other.iter().all(Option::is_some));

    // The advances of the company are off: a type of that rule is held back whatever its name, the others are not.
    set(&w, "loans.advance_enabled", "boolean", false.into()).await;
    assert!(!read(&w, urgent.id).await.offered);
    assert!(read(&w, car.id).await.offered);
    refused(
        ask(&w, &of_type(&urgent, 20_000, 1, "2027-01")).await,
        ErrorCode::Conflict,
        "eligibility",
        "ADVANCE_DISABLED",
    );
    ask(&w, &of_type(&car, 20_000, 1, "2027-01")).await.unwrap();
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_used_type_is_switched_off_and_not_deleted() {
    let w = world().await;
    let car = create(&w, &by_hand("سلفة سيارة", "Car loan"))
        .await
        .unwrap();
    let running = approved(&w, &w.staff, &of_type(&car, 30_000, 1, "2026-12")).await;
    let waiting = ask(&w, &of_type(&car, 40_000, 1, "2027-01")).await.unwrap();
    refused(
        delete(&w, &car).await,
        ErrorCode::Conflict,
        "loan_type_id",
        "TYPE_USED",
    );
    // The database says the same.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let error = sqlx::query("DELETE FROM loan_types WHERE id = $1")
        .bind(car.id)
        .execute(&mut *tx)
        .await
        .unwrap_err();
    assert_eq!(sqlstate(&error), "23503");
    drop(tx);

    let stopped = change(&w, &car, off(true)).await.unwrap();
    assert!(stopped.stopped_at.is_some() && !stopped.offered);
    let wanted = of_type(&car, 50_000, 1, "2027-02");
    let (code, field) = (ErrorCode::Conflict, "loan_type_id");
    refused(ask(&w, &wanted).await, code, field, "TYPE_STOPPED");
    let preview = loans::loans::preview(&w.loans, &caller(&w.staff), &wanted).await;
    refused(preview, code, field, "TYPE_STOPPED");
    // What was asked for before goes on: the request is approved, the loan is paid out and deducted.
    decide_all(
        &w.loans.approvals,
        &w,
        waiting.approval_request_id.unwrap(),
        &[&w.hr, &w.owner],
    )
    .await;
    drain(&w).await;
    for id in [waiting.id, running.id] {
        assert_eq!(pay(&w, id).await.unwrap().stage, LoanStage::Repaying);
    }
    let run = calculated_run(&w, "2026-12").await;
    assert_eq!(
        payslip_line(&w, run, w.senior, "LOAN_INSTALLMENT").await,
        Some(30_000)
    );
    // A second time off keeps the day of the first.
    let again = change(&w, &stopped, off(true)).await.unwrap();
    assert_eq!(again, stopped);
    change(&w, &stopped, off(false)).await.unwrap();
    ask(&w, &wanted).await.unwrap();

    // A ready type goes off in the same way, also for a request that names only its kind.
    let ready = list(&w, &w.hr).await.unwrap().items[0].clone();
    change(&w, &ready, off(true)).await.unwrap();
    let plain = input(None, 10_000, 1, "2027-03");
    refused(ask(&w, &plain).await, code, field, "TYPE_STOPPED");
    w.db.drop_database().await;
}

fn sqlstate(error: &sqlx::Error) -> String {
    let error = error.as_database_error().unwrap();
    error.code().unwrap().into_owned()
}

#[tokio::test]
async fn who_reads_and_who_changes() {
    let w = world().await;
    let car = create(&w, &by_hand("سلفة سيارة", "Car loan"))
        .await
        .unwrap();
    // Everybody who can ask reads the list, without the number of loans.
    let seen = list(&w, &w.staff).await.unwrap();
    assert_eq!(seen.items.len(), 3);
    assert!(!seen.may_change);
    assert!(seen.items.iter().all(|item| item.loan_count.is_none()));

    let patch = LoanTypePatch {
        expected_version: car.version,
        description: Some("synthetic".into()),
        ..Default::default()
    };
    for who in [&w.officer, &w.staff] {
        let by = caller(who);
        let made = types::create(&w.loans, &by, &meta(), &new_type("أ", "A")).await;
        assert_eq!(made.unwrap_err().code, ErrorCode::Forbidden);
        let changed = types::update(&w.loans, &by, &meta(), car.id, &patch).await;
        assert_eq!(changed.unwrap_err().code, ErrorCode::Forbidden);
        let gone = types::delete(&w.loans, &by, &meta(), car.id, car.version).await;
        assert_eq!(gone.unwrap_err().code, ErrorCode::Forbidden);
    }
    types::update(&w.loans, &caller(&w.owner), &meta(), car.id, &patch)
        .await
        .unwrap();
    let nobody = member(w.db.migrator(), w.db.app_user(), w.tenant, &[]).await;
    let error = list(&w, &nobody).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);

    // Another company has its own ready types and finds none of these.
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger =
        member_with_role(w.db.migrator(), w.db.app_user(), other, DefaultRole::Owner).await;
    let theirs = list(&w, &stranger).await.unwrap().items;
    assert_eq!(theirs.len(), 2);
    let ours = list(&w, &w.hr).await.unwrap().items;
    assert!(theirs.iter().all(|t| ours.iter().all(|o| o.id != t.id)));
    let by = caller(&stranger);
    let changed = types::update(&w.loans, &by, &meta(), car.id, &patch).await;
    assert_eq!(changed.unwrap_err().code, ErrorCode::NotFound);
    let gone = types::delete(&w.loans, &by, &meta(), car.id, 2).await;
    assert_eq!(gone.unwrap_err().code, ErrorCode::NotFound);
    let foreign = LoanInput {
        loan_type_id: Some(theirs[0].id),
        ..input(None, 20_000, 1, "2027-01")
    };
    refused(
        ask(&w, &foreign).await,
        ErrorCode::ValidationFailed,
        "loan_type_id",
        "NOT_FOUND",
    );
    w.db.drop_database().await;
}

/// The senior's wage: basic 10,000.00, full 13,000.00.
#[tokio::test]
async fn the_cap_counts_the_full_wage_until_the_company_says_the_basic_one() {
    let w = world().await;
    set(&w, "loans.max_wage_multiple", "integer", 2.into()).await;
    let try_it = async |principal| {
        let wanted = input(None, principal, 24, "2027-01");
        loans::loans::preview(&w.loans, &caller(&w.staff), &wanted)
            .await
            .unwrap()
    };
    assert!(try_it(2_600_000).await.eligible);
    assert!(!try_it(2_600_001).await.eligible);
    set(&w, "loans.wage_basis", "string", "BASIC_WAGE".into()).await;
    assert!(try_it(2_000_000).await.eligible);
    assert!(!try_it(2_000_001).await.eligible);
    refused(
        ask(&w, &input(None, 2_000_001, 24, "2027-01")).await,
        ErrorCode::ValidationFailed,
        "principal",
        "ABOVE_MAX",
    );
    // The share of the consent stays one of the full wage: 1,300.00 is a tenth of it.
    let tenth = loans::loans::preview(
        &w.loans,
        &caller(&w.staff),
        &input(None, 130_000, 1, "2027-01"),
    )
    .await
    .unwrap();
    assert_eq!(tenth.installment_share_bp, Some(1_000));
    assert_eq!(tenth.consent_required, Some(false));
    w.db.drop_database().await;
}

/// q998-3: a request that has chosen its type and is not saved yet keeps the type: whoever deletes it or switches it off at that
/// moment waits for it. The request is stopped half way by a lock on the installments, which it reads after the type.
#[tokio::test]
async fn a_type_taken_by_a_request_at_the_same_moment_is_not_deleted() {
    let w = world().await;
    let car = create(&w, &by_hand("سلفة سيارة", "Car loan"))
        .await
        .unwrap();
    for deletes in [true, false] {
        let mut gate = w.db.migrator().begin().await.unwrap();
        sqlx::query("LOCK TABLE loan_installments IN ACCESS EXCLUSIVE MODE")
            .execute(&mut *gate)
            .await
            .unwrap();
        let wanted = of_type(&car, 20_000, 1, "2027-02");
        let change = async {
            // The request stands at the gate by now, with its type chosen.
            tokio::time::sleep(std::time::Duration::from_millis(700)).await;
            let other = async {
                if deletes {
                    delete(&w, &car).await
                } else {
                    change(&w, &car, off(true)).await.map(|_| ())
                }
            };
            tokio::pin!(other);
            let early = tokio::time::timeout(std::time::Duration::from_millis(700), &mut other);
            assert!(early.await.is_err(), "it did not wait for the request");
            gate.commit().await.unwrap();
            other.await
        };
        let (asked, changed) = tokio::join!(ask(&w, &wanted), change);
        let loan = asked.unwrap();
        assert_eq!(loan.loan_type.unwrap().id, car.id);
        if deletes {
            refused(changed, ErrorCode::Conflict, "loan_type_id", "TYPE_USED");
        } else {
            changed.unwrap();
            let again = ask(&w, &wanted).await;
            refused(again, ErrorCode::Conflict, "loan_type_id", "TYPE_STOPPED");
        }
    }
    w.db.drop_database().await;
}

/// Every loan and installment as text, without the columns of 0130, 0132, 0142 and 0144.
async fn fingerprint(db: &TestDb, tenant: &TenantContext) -> Vec<String> {
    let mut tx = db.app_user().begin_tenant(tenant).await.unwrap();
    sqlx::query_scalar(
        "SELECT (to_jsonb(l) - '{loan_type_id,payout_way,payout_run_id,payout_due_on,guarantor_names,idempotency_key,request_hash}'::text[])::text FROM loans l \
         UNION ALL SELECT to_jsonb(i)::text FROM loan_installments i ORDER BY 1",
    )
    .fetch_all(&mut *tx)
    .await
    .unwrap()
}

/// A company with a loan in every state, as the release before 0130 wrote them: running and not paid out yet, running and paid
/// out, repaid, cancelled, refused and waiting (q998-7).
async fn company_before(db: &TestDb) -> (TenantContext, Uuid) {
    let t = Uuid::now_v7();
    sqlx::query("INSERT INTO tenants (id, name_ar, name_en) VALUES ($1, 'شركة', 'Synthetic Co')")
        .bind(t)
        .execute(db.migrator())
        .await
        .unwrap();
    let tenant = TenantContext {
        tenant_id: TenantId::from_uuid(t),
    };
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let employee: Uuid = sqlx::query_scalar(
        "WITH l AS (INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', 'E') RETURNING id) \
         INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
         family_name_en, nationality, gender, hire_date, legal_entity_id) \
         SELECT $1, 'OLD1', 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', DATE '2020-01-01', id FROM l \
         RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    for (kind, principal, status) in [
        ("LOAN", 1_000_001_i64, "ACTIVE"),
        ("ADVANCE", 250_050, "REJECTED"),
        ("ADVANCE", 70_000, "PENDING"),
        ("LOAN", 810_000, "ACTIVE"),
        ("ADVANCE", 90_900, "COMPLETED"),
        ("LOAN", 33_333, "CANCELLED"),
    ] {
        sqlx::query(
            "WITH l AS (INSERT INTO loans (tenant_id, employee_id, kind, principal, installment_count, first_month) \
                        VALUES ($1, $2, $3, $4, 1, DATE '2026-12-01') RETURNING id) \
             INSERT INTO loan_installments (tenant_id, loan_id, seq, due_month, amount) \
             SELECT $1, id, 1, DATE '2026-12-01', $4 FROM l",
        )
        .bind(t)
        .bind(employee)
        .bind(kind)
        .bind(principal)
        .execute(&mut *tx)
        .await
        .unwrap();
        let mut steps: Vec<&'static str> = Vec::new();
        if status != "PENDING" {
            steps.push("UPDATE loans SET decided_at = now(), status = CASE WHEN $2 = 'COMPLETED' THEN 'ACTIVE' ELSE $2 END \
                        WHERE principal = $1");
        }
        if principal == 810_000 || status == "COMPLETED" {
            steps.push(
                "UPDATE loans SET disbursed_on = DATE '2026-11-20', disbursement_method = 'CASH', \
                        disbursement_recorded_at = now() WHERE principal = $1 AND $2 <> ''",
            );
        }
        if status == "COMPLETED" {
            steps.push("UPDATE loan_installments SET status = 'SETTLED', closed_at = now() WHERE amount = $1 AND $2 <> ''");
            steps.push("UPDATE loans SET status = $2, completed_at = now(), completed_via = 'EARLY_SETTLEMENT' WHERE principal = $1");
        }
        if status == "CANCELLED" || status == "REJECTED" {
            steps.push("UPDATE loan_installments SET status = 'CANCELLED', closed_at = now() WHERE amount = $1 AND $2 <> ''");
        }
        for step in steps {
            let done = sqlx::query(step).bind(principal).bind(status);
            done.execute(&mut *tx).await.unwrap();
        }
    }
    tx.commit().await.unwrap();
    (tenant, employee)
}

#[tokio::test]
async fn the_migration_gives_every_loan_its_type_and_changes_nothing_else() {
    let db = TestDb::create_empty().await;
    // Everything before 0130.
    db::migrations::MIGRATOR
        .run_to(129, db.migrator())
        .await
        .unwrap();
    let companies = [company_before(&db).await, company_before(&db).await];
    let mut before = Vec::new();
    for (tenant, _) in &companies {
        before.push(fingerprint(&db, tenant).await);
    }

    db::migrations::MIGRATOR.run(db.migrator()).await.unwrap();

    for ((tenant, employee), before) in companies.iter().zip(before) {
        assert_eq!(before.len(), 12);
        // `updated_at` too: not one loan was touched.
        assert_eq!(fingerprint(&db, tenant).await, before);
        let t = *tenant.tenant_id.as_uuid();
        let wrong = "SELECT count(*) FROM loans l LEFT JOIN loan_types t ON t.tenant_id = l.tenant_id \
                     AND t.id = l.loan_type_id AND t.kind = l.kind AND t.is_ready WHERE t.id IS NULL";
        // Each one is paid by hand, as before, and stands on no run (0132, q998-4).
        let mut tx = db.app_user().begin_tenant(tenant).await.unwrap();
        let moved: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM loans WHERE payout_way <> 'OUTSIDE' OR payout_run_id IS NOT NULL",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(moved, 0);
        drop(tx);
        // The release before knows no types and writes on, as the api and as the worker.
        for database in [db.app_user(), db.app_worker()] {
            let mut tx = database.begin_tenant(tenant).await.unwrap();
            sqlx::query(
                "INSERT INTO loans (tenant_id, employee_id, kind, principal, installment_count, first_month) \
                 VALUES ($1, $2, 'ADVANCE', 5000, 1, DATE '2027-01-01')",
            )
            .bind(t)
            .bind(employee)
            .execute(&mut *tx)
            .await
            .unwrap();
            let wrong: i64 = sqlx::query_scalar(wrong).fetch_one(&mut *tx).await.unwrap();
            assert_eq!(wrong, 0);
            let types: i64 = sqlx::query_scalar("SELECT count(*) FROM loan_types")
                .fetch_one(&mut *tx)
                .await
                .unwrap();
            assert_eq!(types, 2);
            tx.commit().await.unwrap();
        }
        // The database itself: a loan never changes its type, a type never its rule, and both have the same rule.
        for (statement, wanted) in [
            ("UPDATE loans SET loan_type_id = loan_type_id", "42501"),
            ("UPDATE loan_types SET kind = kind", "42501"),
            (
                "INSERT INTO loans (tenant_id, employee_id, kind, principal, installment_count, first_month, loan_type_id) \
                 SELECT e.tenant_id, e.id, 'LOAN', 5000, 1, DATE '2027-01-01', t.id FROM employees e, loan_types t \
                 WHERE t.kind = 'ADVANCE'",
                "23503",
            ),
            ("UPDATE loan_types SET pays_outside = false", "23514"),
        ] {
            let mut tx = db.app_user().begin_tenant(tenant).await.unwrap();
            let error = sqlx::query(statement).execute(&mut *tx).await.unwrap_err();
            assert_eq!(sqlstate(&error), wanted, "{statement}");
        }
    }
    db.drop_database().await;
}
