//! T-0284: the exemption from attendance deductions alone as a special case: what is refused, several employees in one call, and
//! the list by day and kind in pages. What it does to pay is in `payroll/tests/sheet_pay_db.rs`.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::testing::{member, member_with_role, tenant_with_roles};
use access::{Caller, DataScope, DefaultRole, Principal, Registry, RoleAccess};
use attendance::rules::{
    self, EmployeeRule, EmployeeRuleBatchInput, EmployeeRuleBatchResult, EmployeeRuleDetails,
    EmployeeRuleEndInput, EmployeeRuleInput, RuleFilter, RuleKind, RuleReason, RuleRefusalCode,
};
use attendance::{Attendance, NoAbsences};
use audit::RequestMeta;
use chrono::{NaiveDate, TimeZone, Utc};
use db::testing::TestDb;
use kernel::{AppError, CivilDate, ErrorCode, FakeClock, PageRequest, TenantContext};
use uuid::Uuid;

static ACCESS: RoleAccess = RoleAccess;
const REGISTRY: Registry = Registry::new(&[
    access::PERMISSIONS,
    tenancy::PERMISSIONS,
    approvals::PERMISSIONS,
    people::PERMISSIONS,
    attendance::PERMISSIONS,
]);

/// Today is Fri 11 December 2026. The manager may manage special cases of his team: STAFF.
struct World {
    db: TestDb,
    tenant: TenantContext,
    module: Attendance,
    owner: Principal,
    manager: Principal,
    staff: Uuid,
    other: Uuid,
    third: Uuid,
}

fn civil(y: i32, m: u32, d: u32) -> CivilDate {
    CivilDate::from_naive(NaiveDate::from_ymd_opt(y, m, d).unwrap())
}

fn caller(principal: &Principal) -> Caller<'_> {
    Caller {
        principal: *principal,
        access: &ACCESS,
    }
}

async fn world() -> World {
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let t = *tenant.tenant_id.as_uuid();
    let owner = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::Owner).await;
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let given = sqlx::query(
        "INSERT INTO role_permissions (tenant_id, role_id, permission_code, reach) \
         SELECT $1, id, 'time.exemption.manage', 'ASSIGNED' FROM roles WHERE tenant_id = $1 AND lower(code) = 'manager'",
    )
    .bind(t)
    .execute(&mut *tx)
    .await
    .unwrap();
    assert_eq!(given.rows_affected(), 1);
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', 'Synthetic') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let unit: Uuid = sqlx::query_scalar(
        "INSERT INTO org_units (tenant_id, name_ar, name_en) VALUES ($1, 'مستودع', 'Warehouse') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let mut people = Vec::new();
    for (code, of_unit) in [
        ("MGR", None),
        ("STAFF", Some(unit)),
        ("OTHER", None),
        ("THIRD", None),
    ] {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
             family_name_en, nationality, gender, hire_date, legal_entity_id, org_unit_id) \
             VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', DATE '2020-01-01', $3, $4) \
             RETURNING id",
        )
        .bind(t)
        .bind(code)
        .bind(entity)
        .bind(of_unit)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        people.push(id);
    }
    sqlx::query("UPDATE employees SET manager_id = $2 WHERE tenant_id = $1 AND id = $3")
        .bind(t)
        .bind(people[0])
        .bind(people[1])
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let team = [("manager", DataScope::Team)];
    let manager = member(db.migrator(), db.app_user(), tenant, &team).await;
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    people::directory::seed_user_link(&mut tx, people[0], manager.membership_id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let clock = FakeClock::new(Utc.with_ymd_and_hms(2026, 12, 11, 9, 0, 0).unwrap());
    let module = Attendance::new(db.app_user().clone(), Arc::new(clock), Arc::new(NoAbsences));
    World {
        db,
        tenant,
        module,
        owner,
        manager,
        staff: people[1],
        other: people[2],
        third: people[3],
    }
}

/// Exempt from deductions, or (`punch`) from punching.
fn details(punch: bool, from: CivilDate, to: Option<CivilDate>) -> EmployeeRuleDetails {
    EmployeeRuleDetails {
        punch_exempt: punch,
        deduction_exempt: Some(!punch),
        ramadan_reduced: false,
        effective_from: from,
        effective_to: to,
        reason_code: RuleReason::Field,
        reason_text: None,
    }
}

async fn create(
    w: &World,
    employee: Uuid,
    of: EmployeeRuleDetails,
) -> Result<EmployeeRule, AppError> {
    let input = EmployeeRuleInput {
        employee_id: employee,
        punch_exempt: of.punch_exempt,
        deduction_exempt: of.deduction_exempt.unwrap_or(false),
        ramadan_reduced: of.ramadan_reduced,
        effective_from: of.effective_from,
        effective_to: of.effective_to,
        reason_code: of.reason_code,
        reason_text: of.reason_text,
    };
    rules::create(
        &w.module,
        &caller(&w.owner),
        &RequestMeta::default(),
        &input,
    )
    .await
}

fn refused(error: &AppError) -> (ErrorCode, &str, &str) {
    let detail = &error.details[0];
    (error.code, &detail.field, &detail.code)
}

fn codes(answer: &EmployeeRuleBatchResult) -> Vec<(Uuid, Option<RuleRefusalCode>)> {
    for row in &answer.results {
        assert_ne!(row.rule.is_some(), row.code.is_some());
    }
    answer
        .results
        .iter()
        .map(|row| (row.id, row.code))
        .collect()
}

async fn count(w: &World, sql: &'static str) -> i64 {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query_scalar(sql).fetch_one(&mut *tx).await.unwrap()
}

#[tokio::test]
async fn one_day_has_one_exemption() {
    let w = world().await;
    let invalid = ErrorCode::ValidationFailed;
    let (june, july) = (civil(2027, 6, 1), civil(2027, 7, 1));
    let both = EmployeeRuleDetails {
        deduction_exempt: Some(true),
        ..details(true, june, None)
    };
    let error = create(&w, w.staff, both).await.unwrap_err();
    assert_eq!(
        refused(&error),
        (invalid, "deduction_exempt", "EXEMPTION_TWICE")
    );
    let none = EmployeeRuleDetails {
        deduction_exempt: None,
        ..details(false, june, None)
    };
    let error = create(&w, w.staff, none).await.unwrap_err();
    assert_eq!(refused(&error), (invalid, "punch_exempt", "NOTHING_SET"));

    // The same over two rules of one employee, from either side; the days beside it are free.
    let first = create(&w, w.staff, details(false, june, Some(civil(2027, 6, 30))))
        .await
        .unwrap();
    assert!(first.deduction_exempt && !first.punch_exempt);
    let error = create(&w, w.staff, details(true, civil(2027, 6, 30), None))
        .await
        .unwrap_err();
    assert_eq!(
        refused(&error),
        (invalid, "punch_exempt", "EXEMPTION_TWICE")
    );
    create(&w, w.staff, details(true, july, None))
        .await
        .unwrap();
    create(&w, w.other, details(true, june, None))
        .await
        .unwrap();
    let longer = details(false, june, Some(july));
    let meta = RequestMeta::default();
    let error = rules::update(&w.module, &caller(&w.owner), &meta, first.id, &longer)
        .await
        .unwrap_err();
    assert_eq!(
        refused(&error),
        (invalid, "deduction_exempt", "EXEMPTION_TWICE")
    );
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_batch_answers_for_each_employee() {
    let w = world().await;
    let meta = RequestMeta::default();
    let from = civil(2027, 1, 1);
    let batch = async |who: &Principal, ids: &[Uuid], rule: EmployeeRuleDetails| {
        let input = EmployeeRuleBatchInput {
            employee_ids: ids.to_vec(),
            rule,
        };
        rules::create_many(&w.module, &caller(who), &meta, &input).await
    };
    // Of another company: as unknown as an id that never was.
    let strange = Uuid::now_v7();

    // The owner reaches everybody: two are made, and a repeated and an unknown id stop nobody.
    let ids = [w.other, w.other, strange, w.third];
    let answer = batch(&w.owner, &ids, details(false, from, None))
        .await
        .unwrap();
    assert_eq!((answer.done, answer.refused), (2, 2));
    assert_eq!(
        codes(&answer),
        [
            (w.other, None),
            (w.other, Some(RuleRefusalCode::Duplicate)),
            (strange, Some(RuleRefusalCode::NotFound)),
            (w.third, None)
        ]
    );
    // The manager reaches his team only, and is not told whether an id exists.
    let ids = [w.other, w.staff, strange];
    let answer = batch(&w.manager, &ids, details(false, from, None))
        .await
        .unwrap();
    assert_eq!(
        codes(&answer),
        [
            (w.other, Some(RuleRefusalCode::OutOfReach)),
            (w.staff, None),
            (strange, Some(RuleRefusalCode::OutOfReach))
        ]
    );
    // He may not change a past day; the other exemption already stands on those of THIRD.
    let past = details(false, civil(2026, 12, 1), Some(civil(2026, 12, 5)));
    let answer = batch(&w.manager, &[w.staff], past).await.unwrap();
    assert_eq!(
        codes(&answer),
        [(w.staff, Some(RuleRefusalCode::PastNotAllowed))]
    );
    let answer = batch(&w.owner, &[w.third], details(true, from, None))
        .await
        .unwrap();
    assert_eq!(
        codes(&answer),
        [(w.third, Some(RuleRefusalCode::ExemptionTwice))]
    );
    assert_eq!(
        count(&w, "SELECT count(*) FROM time_employee_rules").await,
        3
    );
    let audited = "SELECT count(*) FROM audit_events WHERE action = 'time.employee_rule.create'";
    assert_eq!(count(&w, audited).await, 3);

    // What is wrong with the call itself is one 400.
    let error = batch(&w.owner, &[], details(false, from, None))
        .await
        .unwrap_err();
    assert_eq!(refused(&error).1, "employee_ids");
    let many: Vec<Uuid> = (0..201).map(|_| Uuid::now_v7()).collect();
    let error = batch(&w.owner, &many, details(false, from, None))
        .await
        .unwrap_err();
    assert_eq!(refused(&error).2, "TOO_MANY");
    let backwards = details(false, from, Some(civil(2026, 12, 31)));
    let error = batch(&w.owner, &[w.staff], backwards).await.unwrap_err();
    assert_eq!(refused(&error).2, "BEFORE_EFFECTIVE_FROM");
    let staff = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        w.tenant,
        DefaultRole::Employee,
    )
    .await;
    let error = batch(&staff, &[w.staff], details(false, from, None))
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    w.db.drop_database().await;
}

#[tokio::test]
async fn several_rules_end_on_one_day() {
    let w = world().await;
    let meta = RequestMeta::default();
    let begun = civil(2026, 1, 5);
    let staff = create(&w, w.staff, details(false, begun, None))
        .await
        .unwrap();
    let other = create(&w, w.other, details(true, begun, None))
        .await
        .unwrap();
    let over = create(&w, w.third, details(false, begun, Some(civil(2026, 2, 1))))
        .await
        .unwrap();
    let later = create(&w, w.third, details(false, civil(2027, 3, 1), None))
        .await
        .unwrap();
    let end = async |who: &Principal, ids: &[Uuid]| {
        let input = EmployeeRuleEndInput {
            rule_ids: ids.to_vec(),
            effective_to: civil(2026, 12, 10),
        };
        rules::end_many(&w.module, &caller(who), &meta, &input)
            .await
            .unwrap()
    };
    // Yesterday is the last day, so no past day changes; the manager has no right on those.
    let answer = end(&w.manager, &[staff.id, other.id]).await;
    assert_eq!(
        codes(&answer),
        [
            (staff.id, None),
            (other.id, Some(RuleRefusalCode::OutOfReach))
        ]
    );
    let ended = answer.results[0].rule.as_ref().unwrap();
    assert_eq!(ended.effective_to, Some(civil(2026, 12, 10)));
    assert!(ended.deduction_exempt);
    let answer = end(&w.owner, &[staff.id, other.id, over.id, later.id]).await;
    assert_eq!(
        codes(&answer),
        [
            (staff.id, Some(RuleRefusalCode::AlreadyEnded)),
            (other.id, None),
            (over.id, Some(RuleRefusalCode::AlreadyEnded)),
            (later.id, Some(RuleRefusalCode::EndsBeforeItBegins))
        ]
    );
    w.db.drop_database().await;
}

#[tokio::test]
async fn the_list_answers_who_is_exempt_on_a_day_in_pages() {
    let w = world().await;
    let (begun, jan) = (civil(2026, 1, 5), civil(2027, 1, 1));
    let ended = create(&w, w.staff, details(false, begun, Some(civil(2026, 3, 1))))
        .await
        .unwrap();
    let staff = create(&w, w.staff, details(false, jan, None))
        .await
        .unwrap();
    let other = create(&w, w.other, details(false, jan, None))
        .await
        .unwrap();
    let punch = create(&w, w.third, details(true, jan, None)).await.unwrap();
    let list = async |who: &Principal, filter: &RuleFilter, page: Option<(u32, Option<String>)>| {
        let page = page.map(|(limit, cursor)| PageRequest::new(Some(limit), cursor).unwrap());
        rules::list(&w.module, &caller(who), filter, page.as_ref()).await
    };
    let ids =
        |list: &rules::EmployeeRuleList| list.items.iter().map(|row| row.id).collect::<Vec<_>>();
    let mut of_january = [staff.id, other.id, punch.id];
    of_january.sort();

    // As before: every rule, the newest start first.
    let all = list(&w.owner, &RuleFilter::default(), None).await.unwrap();
    assert_eq!(ids(&all), [&of_january[..], &[ended.id]].concat());
    assert!(
        !serde_json::to_value(&all.page).unwrap()["has_more"]
            .as_bool()
            .unwrap()
    );
    let row = all.items.iter().find(|row| row.id == staff.id).unwrap();
    assert_eq!(row.org_unit.as_ref().unwrap().name_en, "Warehouse");
    assert!(row.job_title.is_none() && row.work_location.is_none());

    let on = |kind: Option<RuleKind>, day: CivilDate| RuleFilter {
        effective_on: Some(day),
        kind,
        employee_id: None,
    };
    let today = on(Some(RuleKind::DeductionExempt), civil(2027, 1, 1));
    let found = list(&w.owner, &today, None).await.unwrap();
    assert_eq!(found.items.len(), 2);
    assert!(found.items.iter().all(|row| row.deduction_exempt));
    let found = list(&w.owner, &on(Some(RuleKind::PunchExempt), jan), None)
        .await
        .unwrap();
    assert_eq!(ids(&found), [punch.id]);
    let found = list(&w.owner, &on(None, civil(2026, 3, 1)), None)
        .await
        .unwrap();
    assert_eq!(ids(&found), [ended.id]);
    let found = list(&w.owner, &on(None, civil(2026, 3, 2)), None)
        .await
        .unwrap();
    assert!(found.items.is_empty());
    let found = list(&w.owner, &on(Some(RuleKind::RamadanReduced), jan), None)
        .await
        .unwrap();
    assert!(found.items.is_empty());

    // One after the other, none twice and none left out.
    let (mut seen, mut cursor) = (Vec::new(), None);
    for _ in 0..4 {
        let page = Some((1, cursor.clone()));
        let found = list(&w.owner, &RuleFilter::default(), page).await.unwrap();
        seen.extend(ids(&found));
        cursor = serde_json::to_value(&found.page).unwrap()["next_cursor"]
            .as_str()
            .map(str::to_owned);
    }
    assert_eq!(cursor, None);
    assert_eq!(seen, ids(&all));
    let bad = list(
        &w.owner,
        &RuleFilter::default(),
        Some((1, Some("x".into()))),
    )
    .await;
    assert_eq!(refused(&bad.unwrap_err()).1, "cursor");

    // The manager: a page is filled with the rules he may see.
    let found = list(&w.manager, &RuleFilter::default(), Some((2, None)))
        .await
        .unwrap();
    assert_eq!(ids(&found), [staff.id, ended.id]);
    w.db.drop_database().await;
}

/// The column is behind the same wall as the rule: another company neither reads nor changes it.
#[tokio::test]
async fn another_company_sees_no_rule() {
    let w = world().await;
    let rule = create(&w, w.staff, details(false, civil(2027, 1, 1), None))
        .await
        .unwrap();
    let theirs = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let owner =
        member_with_role(w.db.migrator(), w.db.app_user(), theirs, DefaultRole::Owner).await;
    let (them, meta) = (caller(&owner), RequestMeta::default());
    let found = rules::list(&w.module, &them, &RuleFilter::default(), None)
        .await
        .unwrap();
    assert!(found.items.is_empty());
    let end = EmployeeRuleEndInput {
        rule_ids: vec![rule.id],
        effective_to: civil(2027, 2, 1),
    };
    let answer = rules::end_many(&w.module, &them, &meta, &end)
        .await
        .unwrap();
    assert_eq!(codes(&answer), [(rule.id, Some(RuleRefusalCode::NotFound))]);
    let batch = EmployeeRuleBatchInput {
        employee_ids: vec![w.staff],
        rule: details(false, civil(2027, 1, 1), None),
    };
    let answer = rules::create_many(&w.module, &them, &meta, &batch)
        .await
        .unwrap();
    assert_eq!(codes(&answer), [(w.staff, Some(RuleRefusalCode::NotFound))]);
    let mut tx = w.db.app_user().begin_tenant(&theirs).await.unwrap();
    let changed =
        sqlx::query("UPDATE time_employee_rules SET deduction_exempt = false WHERE id = $1")
            .bind(rule.id)
            .execute(&mut *tx)
            .await
            .unwrap();
    assert_eq!(changed.rows_affected(), 0);
    // Else closing the pool waits for it for ever.
    drop(tx);
    w.db.drop_database().await;
}

/// q1032-1: a page that does not know the field edits the rest of a rule and never takes the exemption away unseen.
#[tokio::test]
async fn a_client_that_leaves_the_field_out_keeps_the_exemption() {
    let w = world().await;
    let (owner, meta) = (caller(&w.owner), RequestMeta::default());
    let from = civil(2027, 1, 1);
    let old_client = |punch: bool, ramadan: bool| -> EmployeeRuleDetails {
        serde_json::from_value(serde_json::json!({
            "punch_exempt": punch, "ramadan_reduced": ramadan, "effective_from": "2027-01-01", "reason_code": "FIELD"
        }))
        .unwrap()
    };
    let with_hours = EmployeeRuleDetails {
        ramadan_reduced: true,
        ..details(false, from, None)
    };
    let rule = create(&w, w.staff, with_hours).await.unwrap();
    let change = async |id: Uuid, of: &EmployeeRuleDetails| {
        rules::update(&w.module, &owner, &meta, id, of).await
    };
    for ramadan in [true, false] {
        let changed = change(rule.id, &old_client(false, ramadan)).await.unwrap();
        assert!(changed.deduction_exempt);
        assert_eq!(changed.ramadan_reduced, ramadan);
    }
    let error = change(rule.id, &old_client(true, false)).await.unwrap_err();
    assert_eq!(refused(&error).2, "EXEMPTION_TWICE");
    // Said outright it goes.
    let gone = EmployeeRuleDetails {
        deduction_exempt: Some(false),
        ..old_client(false, true)
    };
    assert!(!change(rule.id, &gone).await.unwrap().deduction_exempt);
    // A rule that has it not stays as it is, and a new one has it not.
    assert!(
        !change(rule.id, &old_client(false, true))
            .await
            .unwrap()
            .deduction_exempt
    );
    let new = EmployeeRuleBatchInput {
        employee_ids: vec![w.other],
        rule: old_client(true, false),
    };
    let new = rules::create_many(&w.module, &owner, &meta, &new)
        .await
        .unwrap();
    assert!(!new.results[0].rule.as_ref().unwrap().deduction_exempt);
    w.db.drop_database().await;
}

/// q1032-2: one waits for the other, so only one of the two exemptions is saved for the same days.
#[tokio::test]
async fn two_writers_at_once_save_one_exemption() {
    let w = world().await;
    for year in 2030..2035 {
        let days = |punch: bool| details(punch, civil(year, 1, 1), Some(civil(year, 12, 31)));
        let (a, b) = tokio::join!(
            create(&w, w.staff, days(false)),
            create(&w, w.staff, days(true))
        );
        assert_ne!(a.is_ok(), b.is_ok());
        let error = a.err().or(b.err()).unwrap();
        assert_eq!(refused(&error).2, "EXEMPTION_TWICE");
    }
    w.db.drop_database().await;
}

/// q1032-4: nobody gives himself an exemption, changes it or takes it back; the account owner may.
#[tokio::test]
async fn nobody_exempts_himself() {
    let w = world().await;
    let meta = RequestMeta::default();
    let (migrator, app) = (w.db.migrator(), w.db.app_user());
    let hr = member_with_role(migrator, app, w.tenant, DefaultRole::HrAdmin).await;
    let mut tx = app.begin_tenant(&w.tenant).await.unwrap();
    for (employee, member) in [(w.third, &hr), (w.other, &w.owner)] {
        people::directory::seed_user_link(&mut tx, employee, member.membership_id)
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
    let from = civil(2027, 1, 1);
    let own = (ErrorCode::Forbidden, "employee_id", "OWN_RECORD");
    let him = caller(&hr);
    for punch in [false, true] {
        let input = EmployeeRuleInput {
            employee_id: w.third,
            punch_exempt: punch,
            deduction_exempt: !punch,
            ramadan_reduced: false,
            effective_from: from,
            effective_to: None,
            reason_code: RuleReason::Field,
            reason_text: None,
        };
        let error = rules::create(&w.module, &him, &meta, &input)
            .await
            .unwrap_err();
        assert_eq!(refused(&error), own);
        let rule = create(&w, w.third, details(punch, from, None))
            .await
            .unwrap();
        let end = EmployeeRuleEndInput {
            rule_ids: vec![rule.id],
            effective_to: civil(2027, 2, 1),
        };
        let answer = rules::end_many(&w.module, &him, &meta, &end).await.unwrap();
        assert_eq!(
            codes(&answer),
            [(rule.id, Some(RuleRefusalCode::OwnRecord))]
        );
        let shorter = details(punch, from, Some(civil(2027, 2, 1)));
        let error = rules::update(&w.module, &him, &meta, rule.id, &shorter)
            .await
            .unwrap_err();
        assert_eq!(refused(&error), own);
        let error = rules::delete(&w.module, &him, &meta, rule.id)
            .await
            .unwrap_err();
        assert_eq!(refused(&error), own);
        rules::delete(&w.module, &caller(&w.owner), &meta, rule.id)
            .await
            .unwrap();
    }
    // In a batch the others are done. Reduced hours are no exemption.
    let batch = EmployeeRuleBatchInput {
        employee_ids: vec![w.third, w.staff],
        rule: details(false, from, None),
    };
    let answer = rules::create_many(&w.module, &him, &meta, &batch)
        .await
        .unwrap();
    assert_eq!(
        codes(&answer),
        [(w.third, Some(RuleRefusalCode::OwnRecord)), (w.staff, None)]
    );
    let hours = EmployeeRuleDetails {
        deduction_exempt: None,
        ramadan_reduced: true,
        ..details(false, from, None)
    };
    let batch = EmployeeRuleBatchInput {
        employee_ids: vec![w.third],
        rule: hours,
    };
    let answer = rules::create_many(&w.module, &him, &meta, &batch)
        .await
        .unwrap();
    assert_eq!(codes(&answer), [(w.third, None)]);
    create(&w, w.other, details(false, from, None))
        .await
        .unwrap();
    w.db.drop_database().await;
}
