//! What a day taken off is priced from, set for the company and for a pay group (T-0280 S3d): what the next calculation takes,
//! what a run that was approved keeps, and what is refused. Each item by itself is in the unit tests of `item_rules`. Synthetic
//! data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod group_world;

use access::DefaultRole;
use group_world::{World, caller, forbidden, group, locked, member, meta, refused, world};
use kernel::ErrorCode;
use payroll::attendance_items::{
    self, AttendanceItem, AttendanceItemCheckInput, AttendanceItemInput,
};
use payroll::calc::PayLine;
use payroll::corrections::{
    self, PayslipCorrectedLine, PayslipCorrectionDraft, PayslipCorrectionStart,
};
use payroll::formula::Part;
use payroll::item_base::BASE_ITEMS;
use payroll::pay_groups::PayGroupMemberInput;
use payroll::pay_items::{self, PayItemKind, PayItemPatch};
use payroll::payslips::Payslip;
use serde_json::{Value, json};
use uuid::Uuid;

const UNPAID_LEAVE: &str = "UNPAID_LEAVE";

fn var(key: &str) -> Value {
    json!({"type": "VARIABLE", "key": key})
}

fn base(parts: Value) -> Vec<Part> {
    serde_json::from_value(parts).unwrap()
}

fn basic() -> Vec<Part> {
    base(json!([var("BASIC_SALARY")]))
}

/// As [`group_world::world`], with housing of 1 500.00 and two days of unpaid leave in January for the first two.
async fn on_leave() -> World {
    let w = world().await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    leave::ensure_setup(&mut tx).await.unwrap();
    sqlx::query("UPDATE contracts SET housing_allowance = 150000")
        .execute(&mut *tx)
        .await
        .unwrap();
    for person in &w.people[..2] {
        sqlx::query(
            "INSERT INTO leave_requests (tenant_id, employee_id, leave_type_id, leave_type_code, start_date, end_date, \
             days, pay_breakdown, status, decided_at) \
             SELECT $1, $2, id, code, DATE '2027-01-11', DATE '2027-01-12', 2, '[]', 'APPROVED', \
                    TIMESTAMPTZ '2027-01-10 09:00:00+00' \
             FROM leave_types WHERE tenant_id = $1 AND code = 'unpaid' ORDER BY effective_from DESC LIMIT 1",
        )
        .bind(*w.tenant.tenant_id.as_uuid())
        .bind(person)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
    w
}

async fn item(w: &World, code: &str, scope: Option<Uuid>) -> AttendanceItem {
    let list = attendance_items::list(&w.module, &caller(&w.hr), scope)
        .await
        .unwrap();
    assert_eq!(
        list.items
            .iter()
            .map(|i| i.code.as_str())
            .collect::<Vec<_>>(),
        BASE_ITEMS
    );
    list.items.into_iter().find(|i| i.code == code).unwrap()
}

async fn set(w: &World, scope: Option<Uuid>, base: Option<Vec<Part>>) -> AttendanceItem {
    let input = AttendanceItemInput {
        expected_version: item(w, UNPAID_LEAVE, scope).await.version,
        enabled: None,
        base,
        formula: None,
        fixed: None,
        payment_way: None,
        default_payment_way: None,
        description: None,
    };
    attendance_items::set(
        &w.module,
        &caller(&w.hr),
        &meta(),
        UNPAID_LEAVE,
        scope,
        &input,
    )
    .await
    .unwrap()
}

async fn slip(w: &World, run: Uuid, who: usize) -> Payslip {
    payroll::payslips::get(&w.module, &caller(&w.hr), run, w.people[who])
        .await
        .unwrap()
}

fn whole(payslip: &Payslip) -> Value {
    let mut value = serde_json::to_value(payslip).unwrap();
    value.as_object_mut().unwrap().remove("id");
    value
}

fn line(payslip: &Payslip) -> &PayLine {
    let mut of = payslip.lines.iter().filter(|l| l.code == UNPAID_LEAVE);
    of.next().unwrap()
}

#[tokio::test]
async fn the_base_of_the_group_wins_and_without_one_everything_is_as_before() {
    let w = on_leave().await;
    let a = group(&w, "مجموعة أ").await;
    let placed = PayGroupMemberInput {
        employee_id: w.people[1],
        from_month: "2027-01".into(),
        expected_pay_group_id: None,
    };
    payroll::pay_groups::place(&w.module, &caller(&w.hr), &meta(), a, &placed)
        .await
        .unwrap();
    let default = w.default_group().await;
    let (ours, theirs) = (w.open(default, "2027-01").await, w.open(a, "2027-01").await);
    for run in [ours, theirs] {
        w.calculate(run).await;
    }
    let before = [
        slip(&w, ours, 0).await,
        slip(&w, theirs, 1).await,
        slip(&w, ours, 2).await,
    ];
    // 7 500.00 and 6 500.00 a month: two days.
    assert_eq!(line(&before[0]).amount, 50_000);
    assert_eq!(line(&before[1]).amount, 43_333);
    assert!(line(&before[0]).formula.is_none());

    let built_in = item(&w, UNPAID_LEAVE, None).await;
    assert_eq!(built_in.base, base(json!([var("FULL_PACKAGE")])));
    assert!(built_in.base_inherited && built_in.version == 0);
    assert_eq!(
        built_in.formula.sentence.en,
        "((Full wage) ÷ Days of the month) × Number of days"
    );

    // The full wage written down is the one that is built in.
    set(&w, None, Some(built_in.base.clone())).await;
    for run in [ours, theirs] {
        assert!(w.run(run).await.needs_recalculation);
        w.calculate(run).await;
    }
    assert_eq!(whole(&slip(&w, ours, 0).await), whole(&before[0]));

    let company = set(&w, None, Some(basic())).await;
    assert!(!company.base_inherited && company.version == 2);
    let inherited = item(&w, UNPAID_LEAVE, Some(a)).await;
    assert!(inherited.base_inherited && inherited.base == basic() && inherited.version == 0);
    for run in [ours, theirs] {
        w.calculate(run).await;
    }
    let now = slip(&w, ours, 0).await;
    assert_eq!(line(&now).amount, 40_000);
    let said = line(&now).formula.as_ref().unwrap();
    let values: Vec<&str> = said.values.iter().map(|v| v.value.as_str()).collect();
    assert_eq!(values, ["6000", "30", "2"]);
    assert_eq!(said.lowered_to, None);
    assert_eq!(
        now.net_amount.halalas(),
        before[0].net_amount.halalas() + 10_000
    );
    assert_eq!(line(&slip(&w, theirs, 1).await).amount, 33_333);
    // Nobody without such a day is moved.
    assert_eq!(slip(&w, ours, 2).await.lines, before[2].lines);

    // The group: three times the full wage, lowered to what the law allows. The company's run is not touched.
    let three = base(
        json!([var("FULL_PACKAGE"), {"type": "OPERATOR", "name": "TIMES"}, {"type": "NUMBER", "value": "3"}]),
    );
    set(&w, Some(a), Some(three)).await;
    assert!(!w.run(ours).await.needs_recalculation);
    assert!(w.run(theirs).await.needs_recalculation);
    w.calculate(theirs).await;
    let capped = slip(&w, theirs, 1).await;
    assert_eq!(line(&capped).amount, 43_333);
    assert_eq!(
        line(&capped).formula.as_ref().unwrap().lowered_to,
        Some(43_333)
    );

    // Nothing stated any more: the payslips of the beginning.
    set(&w, Some(a), None).await;
    set(&w, None, None).await;
    for run in [ours, theirs] {
        w.calculate(run).await;
    }
    assert_eq!(whole(&slip(&w, ours, 0).await), whole(&before[0]));
    assert_eq!(whole(&slip(&w, theirs, 1).await), whole(&before[1]));
    w.db.drop_database().await;
}

#[tokio::test]
async fn an_approved_month_keeps_its_base_also_in_a_correction_and_after_a_reopening() {
    let w = on_leave().await;
    let default = w.default_group().await;
    set(&w, None, Some(basic())).await;
    let run = w.open(default, "2027-01").await;
    locked(&w, run).await;
    let approved = slip(&w, run, 0).await;
    assert_eq!(line(&approved).amount, 40_000);
    let rates = approved.facts.attendance.as_ref().unwrap().rates.as_ref();
    let kept = serde_json::to_value(&rates.unwrap().bases).unwrap();
    assert_eq!(kept[UNPAID_LEAVE]["monthly"], "6000");

    set(&w, None, None).await;
    assert!(!w.run(run).await.needs_recalculation);
    let preview = async |draft: &PayslipCorrectionDraft| {
        corrections::preview(&w.module, &caller(&w.hr), run, w.people[0], draft)
            .await
            .unwrap()
    };
    let data = PayslipCorrectionDraft {
        start_from: Some(PayslipCorrectionStart::Data),
        ..Default::default()
    };
    assert!(!preview(&data).await.changed);
    // One day instead of two, and a day added: the first at the base of that month, the second at the full wage.
    for start in [PayslipCorrectionStart::Paid, PayslipCorrectionStart::Data] {
        let typed = |code: &str| PayslipCorrectedLine {
            code: code.into(),
            days: Some(1),
            minutes: None,
            amount: None,
        };
        let draft = PayslipCorrectionDraft {
            start_from: Some(start),
            lines: Some(vec![typed(UNPAID_LEAVE), typed("WORK_DAYS_ADDED")]),
            ..Default::default()
        };
        let shown = preview(&draft).await;
        assert_eq!(
            shown.figures.net_difference.halalas(),
            20_000 + 25_000,
            "{start:?}"
        );
    }

    let input = payroll::reopen::PayrollRunReopenInput {
        reason: "Synthetic reason".into(),
        expected_reopen_count: 0,
        acknowledge_bank_file: false,
    };
    payroll::reopen::reopen(&w.module, &caller(&w.owner), &meta(), run, &input)
        .await
        .unwrap();
    w.calculate(run).await;
    assert_eq!(line(&slip(&w, run, 0).await), line(&approved));
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_switch_is_offered_only_where_it_works_and_an_approved_month_keeps_it() {
    let w = on_leave().await;
    let default = w.default_group().await;
    let switch = async |code: &str, scope, enabled| {
        let input = AttendanceItemInput {
            expected_version: item(&w, code, scope).await.version,
            enabled: Some(enabled),
            base: None,
            formula: None,
            fixed: None,
            payment_way: None,
            default_payment_way: None,
            description: None,
        };
        attendance_items::set(&w.module, &caller(&w.hr), &meta(), code, scope, &input).await
    };
    // (code, for the company, for a group, in force for the company at first, its company setting)
    for (code, company, of_group, on, key) in [
        ("UNPAID_LEAVE", false, false, true, None),
        ("SICK_LEAVE_REDUCED", false, false, true, None),
        ("ABSENCE", true, true, true, None),
        ("LATE", false, true, false, Some("payroll.late_deduction")),
        (
            "EARLY_LEAVE",
            false,
            true,
            false,
            Some("payroll.early_leave_deduction"),
        ),
        (
            "SHORT_HOURS",
            false,
            true,
            false,
            Some("payroll.short_hours_deduction"),
        ),
        (
            "MISSING_PUNCH",
            false,
            true,
            false,
            Some("payroll.missing_punch_deduction"),
        ),
        ("DISCIPLINARY_DEDUCTION", false, false, true, None),
        ("OVERTIME", false, false, true, None),
    ] {
        for (scope, offered) in [(None, company), (Some(default), of_group)] {
            let now = item(&w, code, scope).await;
            assert_eq!((now.may_switch, now.enabled), (offered, on), "{code}");
            assert_eq!(now.setting_key.as_deref(), key);
            if !offered {
                refused(
                    switch(code, scope, !on).await,
                    ErrorCode::ValidationFailed,
                    "enabled",
                    "NOT_OFFERED",
                );
            }
            assert_eq!(now.may_switch_on, offered, "{code}");
            // This company pays from live attendance.
            let from_sheets = ["EARLY_LEAVE", "SHORT_HOURS", "MISSING_PUNCH"].contains(&code);
            assert_eq!(now.has_effect, !from_sheets, "{code}");
            if ["LATE", "EARLY_LEAVE", "SHORT_HOURS"].contains(&code) && offered {
                let on = switch(code, scope, true).await.unwrap();
                assert!(on.enabled && !on.enabled_inherited);
                let off = switch(code, scope, false).await.unwrap();
                assert!(!off.enabled && !off.enabled_inherited);
            }
        }
    }

    switch("ABSENCE", Some(default), false).await.unwrap();
    let run = w.open(default, "2027-01").await;
    locked(&w, run).await;
    let kept = async || {
        let rates = slip(&w, run, 0).await.facts.attendance.unwrap().rates;
        serde_json::to_value(rates.unwrap().switches).unwrap()
    };
    let stated =
        json!({"ABSENCE": false, "EARLY_LEAVE": false, "LATE": false, "SHORT_HOURS": false});
    assert_eq!(kept().await, stated);
    switch("ABSENCE", Some(default), true).await.unwrap();
    let input = payroll::reopen::PayrollRunReopenInput {
        reason: "Synthetic reason".into(),
        expected_reopen_count: 0,
        acknowledge_bank_file: false,
    };
    payroll::reopen::reopen(&w.module, &caller(&w.owner), &meta(), run, &input)
        .await
        .unwrap();
    w.calculate(run).await;
    assert_eq!(kept().await, stated);
    w.db.drop_database().await;
}

#[tokio::test]
async fn what_cannot_be_a_base_is_refused_and_an_allowance_in_it_stays() {
    let w = on_leave().await;
    let who = caller(&w.hr);
    let invalid = ErrorCode::ValidationFailed;
    let send = async |scope, version, base| {
        let input = AttendanceItemInput {
            expected_version: version,
            enabled: None,
            base: Some(base),
            formula: None,
            fixed: None,
            payment_way: None,
            default_payment_way: None,
            description: None,
        };
        attendance_items::set(&w.module, &who, &meta(), UNPAID_LEAVE, scope, &input).await
    };
    for (parts, field, code) in [
        (json!([]), "base", "EMPTY"),
        (json!([var("DAYS")]), "base.0", "VARIABLE_NOT_ALLOWED"),
        (
            json!([var("FIXED_AMOUNT")]),
            "base.0",
            "VARIABLE_NOT_ALLOWED",
        ),
        (
            json!([{"type": "ITEM", "code": "NOT_THERE"}]),
            "base.0",
            "UNKNOWN_ITEM",
        ),
        (
            json!([{"type": "ITEM", "code": "COMMISSION_ALLOWANCE"}]),
            "base.0",
            "ITEM_OFF",
        ),
    ] {
        let parts = base(parts);
        refused(send(None, 0, parts.clone()).await, invalid, field, code);
        let input = AttendanceItemCheckInput {
            base: Some(parts),
            formula: None,
            fixed: None,
            sample: None,
        };
        let checked = attendance_items::check(&w.module, &who, UNPAID_LEAVE, &input)
            .await
            .unwrap();
        assert!(!checked.valid && checked.problems[0].code.code() == code);
    }
    let unknown = send(Some(Uuid::max()), 0, basic()).await;
    assert_eq!(unknown.unwrap_err().code, ErrorCode::NotFound);
    for code in ["SUSPENSION_UNPAID", "BONUS", "TRANSPORT"] {
        let input = AttendanceItemInput::default();
        let answer = attendance_items::set(&w.module, &who, &meta(), code, None, &input).await;
        assert_eq!(answer.unwrap_err().code, ErrorCode::NotFound, "{code}");
    }

    // An allowance the base names is neither switched off nor deleted.
    let transport = base(json!([{"type": "ITEM", "code": "TRANSPORT"}]));
    send(None, 0, transport).await.unwrap();
    refused(
        send(None, 0, basic()).await,
        ErrorCode::Conflict,
        "expected_version",
        "STALE_VERSION",
    );
    let off = PayItemPatch {
        stopped: Some(true),
        ..Default::default()
    };
    let kind = PayItemKind::Allowance;
    let stopped = pay_items::update(&w.module, &who, &meta(), kind, "TRANSPORT", &off).await;
    let error = stopped.unwrap_err();
    assert_eq!(error.details[0].code, "IN_FORMULA");
    assert_eq!(
        (
            error.details[1].field.as_str(),
            error.details[1].code.as_str()
        ),
        ("formula_of:UNPAID_LEAVE", "COMPANY")
    );

    let employee = member(&w, DefaultRole::Employee).await;
    let (them, input) = (caller(&employee), AttendanceItemInput::default());
    forbidden(
        attendance_items::list(&w.module, &them, None).await,
        "the list",
    );
    forbidden(
        attendance_items::set(&w.module, &them, &meta(), UNPAID_LEAVE, None, &input).await,
        "a change",
    );
    w.db.drop_database().await;
}

/// Three hours of overtime of E1: 6 000.00 basic and 1 500.00 housing, so 31.25 an hour and 12.50 on top.
#[tokio::test]
async fn overtime_follows_its_base_and_a_penalty_marks_no_run() {
    let w = on_leave().await;
    let default = w.default_group().await;
    let run = w.open(default, "2027-01").await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO payroll_run_entries (tenant_id, run_id, employee_id, kind, code, overtime_minutes) \
         VALUES ($1, $2, $3, 'OVERTIME', 'OVERTIME', 180)",
    )
    .bind(*w.tenant.tenant_id.as_uuid())
    .bind(run)
    .bind(w.people[0])
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let paid = async || {
        w.calculate(run).await;
        let slip = slip(&w, run, 0).await;
        let mut lines = slip.lines.into_iter().filter(|l| l.code == "OVERTIME");
        let line = lines.next().unwrap();
        (line.amount, line.formula.map(|rule| rule.raised_to))
    };
    let set = async |code: &str, scope, base| {
        let input = AttendanceItemInput {
            expected_version: item(&w, code, scope).await.version,
            enabled: None,
            base,
            formula: None,
            fixed: None,
            payment_way: None,
            default_payment_way: None,
            description: None,
        };
        attendance_items::set(&w.module, &caller(&w.hr), &meta(), code, scope, &input)
            .await
            .unwrap()
    };
    assert_eq!(paid().await, (13_125, None));
    let built_in = item(&w, "OVERTIME", None).await;
    assert_eq!(built_in.kind, PayItemKind::Addition);
    assert_eq!(built_in.base, base(json!([var("FULL_PACKAGE")])));

    set("OVERTIME", None, Some(basic())).await;
    assert!(w.run(run).await.needs_recalculation);
    assert_eq!(paid().await, (13_125, Some(Some(13_125))));
    let twice = base(
        json!([var("FULL_PACKAGE"), {"type": "OPERATOR", "name": "TIMES"}, {"type": "NUMBER", "value": "2"}]),
    );
    set("OVERTIME", Some(default), Some(twice)).await;
    assert_eq!(paid().await, (22_500, Some(None)));

    // A penalty starts from the basic salary; no run reads what it is priced from.
    let penalty = item(&w, "DISCIPLINARY_DEDUCTION", None).await;
    assert_eq!(
        (penalty.kind, penalty.base),
        (PayItemKind::Deduction, basic())
    );
    let full = base(json!([var("FULL_PACKAGE")]));
    let stated = set("DISCIPLINARY_DEDUCTION", None, Some(full.clone())).await;
    assert_eq!((stated.base, stated.base_inherited), (full, false));
    assert!(!w.run(run).await.needs_recalculation);
    assert_eq!(paid().await, (22_500, Some(None)));
    let rules: Value = {
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        sqlx::query_scalar("SELECT item_rules FROM payroll_runs WHERE id = $1")
            .bind(run)
            .fetch_one(&mut *tx)
            .await
            .unwrap()
    };
    let kept: Vec<&String> = rules.as_object().unwrap().keys().collect();
    assert_eq!(kept, ["OVERTIME"]);
    w.db.drop_database().await;
}

/// HOURS × HOURS × 100 ÷ (HOURS − 1): 450 for three hours, 400 for two, and nothing that can be worked out for one.
fn own_formula() -> Vec<Part> {
    let op = |name: &str| json!({"type": "OPERATOR", "name": name});
    let number = |value: &str| json!({"type": "NUMBER", "value": value});
    base(json!([
        var("HOURS"),
        op("TIMES"),
        var("HOURS"),
        op("TIMES"),
        number("100"),
        op("DIVIDED_BY"),
        {"type": "OPEN"},
        var("HOURS"),
        op("MINUS"),
        number("1"),
        {"type": "CLOSE"}
    ]))
}

async fn whole_formula_setting(w: &World, on: bool) {
    let change = tenancy::settings::SettingChange {
        key: tenancy::settings::OVERTIME_WHOLE_FORMULA.to_owned(),
        value: Some(on.into()),
    };
    tenancy::settings::update_settings(w.db.app_user(), &caller(&w.hr), &meta(), &[change])
        .await
        .unwrap();
}

/// [`on_leave`] with three hours of overtime of E1 in January: 131.25 as it is built in.
async fn with_overtime() -> (World, Uuid, Uuid) {
    let w = on_leave().await;
    let default = w.default_group().await;
    let run = w.open(default, "2027-01").await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO payroll_run_entries (tenant_id, run_id, employee_id, kind, code, overtime_minutes) \
         VALUES ($1, $2, $3, 'OVERTIME', 'OVERTIME', 180)",
    )
    .bind(*w.tenant.tenant_id.as_uuid())
    .bind(run)
    .bind(w.people[0])
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    (w, default, run)
}

async fn overtime_of(w: &World, run: Uuid) -> PayLine {
    let lines = slip(w, run, 0).await.lines;
    lines.into_iter().find(|l| l.code == "OVERTIME").unwrap()
}

/// What `scope` states about overtime from now on.
async fn write_overtime(
    w: &World,
    scope: Option<Uuid>,
    base: Option<Vec<Part>>,
    formula: Option<Vec<Part>>,
) -> Result<AttendanceItem, kernel::AppError> {
    let input = AttendanceItemInput {
        expected_version: item(w, "OVERTIME", scope).await.version,
        enabled: None,
        base,
        formula: Some(formula),
        fixed: None,
        payment_way: None,
        default_payment_way: None,
        description: None,
    };
    attendance_items::set(
        &w.module,
        &caller(&w.hr),
        &meta(),
        "OVERTIME",
        scope,
        &input,
    )
    .await
}

#[tokio::test]
async fn the_whole_formula_of_overtime_waits_for_the_setting_and_changes_no_pay_before() {
    let (w, default, run) = with_overtime().await;
    let invalid = ErrorCode::ValidationFailed;
    let who = caller(&w.hr);
    w.calculate(run).await;
    let before = slip(&w, run, 0).await;
    assert_eq!(overtime_of(&w, run).await.amount, 13_125);

    // Off at the start.
    let overtime = item(&w, "OVERTIME", None).await;
    assert!(!overtime.may_write_formula && !overtime.whole_formula);
    let words = async || {
        let list = attendance_items::list(&w.module, &who, None).await.unwrap();
        list.formula_words
    };
    assert_eq!(words().await, None);
    let check = async |code: &str, base, formula| {
        let input = AttendanceItemCheckInput {
            base,
            formula,
            fixed: None,
            sample: None,
        };
        attendance_items::check(&w.module, &who, code, &input).await
    };
    let own = || Some(own_formula());
    for scope in [None, Some(default)] {
        let refusal = write_overtime(&w, scope, None, own()).await;
        refused(refusal, invalid, "formula", "NOT_OFFERED");
    }
    let refusal = check("OVERTIME", None, own()).await;
    refused(refusal, invalid, "formula", "NOT_OFFERED");

    // On: it can be written, and as long as nobody does, every payslip stays.
    whole_formula_setting(&w, true).await;
    assert!(!w.run(run).await.needs_recalculation);
    w.calculate(run).await;
    assert_eq!(whole(&slip(&w, run, 0).await), whole(&before));
    let offered = words().await.unwrap();
    let keys: Vec<&str> = offered.variables.iter().map(|v| v.key.key()).collect();
    assert_eq!(
        keys,
        [
            "FULL_PACKAGE",
            "BASIC_SALARY",
            "DAYS_IN_MONTH",
            "HOURS_IN_DAY",
            "RATE",
            "HOURS"
        ]
    );
    assert_eq!((offered.max_parts, offered.max_depth), (400, 12));
    assert!(offered.items.iter().any(|item| item.code == "TRANSPORT"));
    for code in BASE_ITEMS {
        let may = item(&w, code, None).await.may_write_formula;
        assert_eq!(may, code == "OVERTIME", "{code}");
    }
    let refusal = check("ABSENCE", None, own()).await;
    refused(refusal, invalid, "formula", "NOT_OFFERED");
    let refusal = check("OVERTIME", None, None).await;
    refused(refusal, invalid, "base", "REQUIRED");
    let refusal = write_overtime(&w, None, Some(basic()), own()).await;
    refused(refusal, invalid, "formula", "NOT_ALLOWED");
    for (part, code) in [
        (var("NO_SUCH"), "UNKNOWN_VARIABLE"),
        (var("WORKING_DAYS"), "VARIABLE_NOT_ALLOWED"),
        (json!({"type": "ITEM", "code": "NOT_THERE"}), "UNKNOWN_ITEM"),
    ] {
        let wrong = base(json!([part]));
        let refusal = write_overtime(&w, None, None, Some(wrong.clone())).await;
        refused(refusal, invalid, "formula.0", code);
        let checked = check("OVERTIME", None, Some(wrong)).await.unwrap();
        assert!(!checked.valid && checked.problems[0].code.code() == code);
    }
    let checked = check("OVERTIME", None, own()).await.unwrap();
    assert!(checked.valid);
    assert_eq!(
        checked.sentence.en,
        "Number of hours × Number of hours × 100 ÷ (Number of hours − 1)"
    );

    // The formula that is shown, saved as it is: a base, and the same pay.
    let shown = item(&w, "OVERTIME", None).await.formula.parts;
    let saved = write_overtime(&w, None, None, Some(shown)).await.unwrap();
    assert!(!saved.whole_formula && !saved.base_inherited);
    assert_eq!(saved.base, base(json!([var("FULL_PACKAGE")])));
    w.calculate(run).await;
    assert_eq!(whole(&slip(&w, run, 0).await), whole(&before));

    // His own, and the pay group over it.
    let saved = write_overtime(&w, None, None, own()).await.unwrap();
    assert!(saved.whole_formula && saved.base.is_empty());
    assert_eq!(saved.formula.parts, own_formula());
    assert!(w.run(run).await.needs_recalculation);
    w.calculate(run).await;
    let line = overtime_of(&w, run).await;
    assert_eq!(line.amount, 45_000);
    assert!(line.overtime.unwrap().whole_formula);
    let of_group = item(&w, "OVERTIME", Some(default)).await;
    assert!(of_group.whole_formula && of_group.base_inherited);
    let low = base(json!([{"type": "NUMBER", "value": "1"}]));
    write_overtime(&w, Some(default), None, Some(low))
        .await
        .unwrap();
    w.calculate(run).await;
    let line = overtime_of(&w, run).await;
    assert_eq!(line.amount, 13_125);
    assert_eq!(line.formula.unwrap().raised_to, Some(13_125));
    w.db.drop_database().await;
}

#[tokio::test]
async fn switching_the_setting_off_keeps_the_formula_that_is_in_force() {
    let (w, _, run) = with_overtime().await;
    whole_formula_setting(&w, true).await;
    write_overtime(&w, None, None, Some(own_formula()))
        .await
        .unwrap();
    w.calculate(run).await;
    let on = slip(&w, run, 0).await;
    assert_eq!(overtime_of(&w, run).await.amount, 45_000);

    whole_formula_setting(&w, false).await;
    assert!(!w.run(run).await.needs_recalculation);
    w.calculate(run).await;
    assert_eq!(whole(&slip(&w, run, 0).await), whole(&on));
    // The answer says that it is in force and that no other one can be written.
    let shown = item(&w, "OVERTIME", None).await;
    assert!(shown.whole_formula && !shown.may_write_formula);
    assert_eq!(shown.formula.parts, own_formula());
    let again = write_overtime(&w, None, None, Some(own_formula()))
        .await
        .unwrap();
    assert_eq!(again, shown);
    let another = base(json!([var("HOURS")]));
    refused(
        write_overtime(&w, None, None, Some(another)).await,
        ErrorCode::ValidationFailed,
        "formula",
        "NOT_OFFERED",
    );
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_base_replaces_the_whole_formula_while_the_setting_is_off_and_a_locked_month_keeps_it() {
    let (w, default, run) = with_overtime().await;
    whole_formula_setting(&w, true).await;
    write_overtime(&w, None, None, Some(own_formula()))
        .await
        .unwrap();
    whole_formula_setting(&w, false).await;
    locked(&w, run).await;
    // February opens once January is closed.
    let later = w.open(default, "2027-02").await;
    w.calculate(later).await;
    let approved = overtime_of(&w, run).await;
    assert_eq!(approved.amount, 45_000);

    let full = base(json!([var("FULL_PACKAGE")]));
    // Somebody who does not say that the formula goes removes none.
    for base in [Some(full.clone()), None] {
        let unsaid = AttendanceItemInput {
            expected_version: item(&w, "OVERTIME", None).await.version,
            base,
            ..Default::default()
        };
        let by = caller(&w.hr);
        refused(
            attendance_items::set(&w.module, &by, &meta(), "OVERTIME", None, &unsaid).await,
            ErrorCode::ValidationFailed,
            "formula",
            "REQUIRED",
        );
    }
    let replaced = write_overtime(&w, None, Some(full.clone()), None)
        .await
        .unwrap();
    assert!(!replaced.whole_formula && !replaced.may_write_formula);
    assert_eq!(replaced.base, full);
    assert!(w.run(later).await.needs_recalculation);
    assert!(!w.run(run).await.needs_recalculation);
    assert_eq!(overtime_of(&w, run).await, approved);

    // A correction of the locked month still asks its formula: two hours are 400.00, and one hour cannot be worked out.
    let correct = async |minutes: i32| {
        let draft = PayslipCorrectionDraft {
            start_from: Some(PayslipCorrectionStart::Data),
            lines: Some(vec![PayslipCorrectedLine {
                code: "OVERTIME".into(),
                days: None,
                minutes: Some(minutes),
                amount: None,
            }]),
            ..Default::default()
        };
        corrections::preview(&w.module, &caller(&w.hr), run, w.people[0], &draft).await
    };
    let two = correct(120).await.unwrap();
    assert_eq!(two.figures.net_difference.halalas(), -5_000);
    let one = correct(60).await.unwrap_err();
    assert_eq!(one.code, ErrorCode::Conflict);
    assert_eq!(one.details[0].code, "FORMULA_STOPPED");
    w.db.drop_database().await;
}

/// T-0280 S3l: the company describes an item that attendance works out. It moves no run and no base, and a client that does not know
/// the field takes nothing away; the pay group reads it and states none.
#[tokio::test]
async fn the_company_describes_an_attendance_item() {
    let w = on_leave().await;
    let a = group(&w, "مجموعة أ").await;
    let run = w.open(w.default_group().await, "2027-01").await;
    w.calculate(run).await;
    let write =
        async |scope: Option<Uuid>, code: &str, base: Option<Vec<Part>>, text: Option<&str>| {
            let input = AttendanceItemInput {
                expected_version: item(&w, code, scope).await.version,
                enabled: None,
                base,
                description: text.map(str::to_owned),
                ..Default::default()
            };
            attendance_items::set(&w.module, &caller(&w.hr), &meta(), code, scope, &input).await
        };
    for code in BASE_ITEMS {
        assert_eq!(item(&w, code, None).await.description, None);
        let text = format!("  synthetic words on {code} ");
        let now = write(None, code, None, Some(&text)).await.unwrap();
        assert_eq!(now.description.as_deref(), Some(text.trim()));
        assert!(now.base_inherited && now.version == 1, "{code}");
        // The same again writes nothing.
        assert_eq!(write(None, code, None, Some(&text)).await.unwrap(), now);
    }
    assert!(!w.run(run).await.needs_recalculation);
    let words = Some("synthetic words on UNPAID_LEAVE");
    let of_group = item(&w, UNPAID_LEAVE, Some(a)).await;
    assert_eq!(
        (of_group.description.as_deref(), of_group.version),
        (words, 0)
    );

    // A base alone keeps the words, also when it goes again; the group's setting does not touch them.
    for base in [Some(basic()), None] {
        let now = write(None, UNPAID_LEAVE, base.clone(), None).await.unwrap();
        assert_eq!(
            (now.description.as_deref(), now.base_inherited),
            (words, base.is_none())
        );
        let theirs = write(Some(a), UNPAID_LEAVE, base, None).await.unwrap();
        assert_eq!(theirs.description.as_deref(), words);
    }
    let bad = ErrorCode::ValidationFailed;
    let long = "x".repeat(501);
    for (scope, text, code) in [
        (Some(a), "x", "NOT_OFFERED"),
        (None, long.as_str(), "TOO_LONG"),
    ] {
        refused(
            write(scope, UNPAID_LEAVE, None, Some(text)).await,
            bad,
            "description",
            code,
        );
    }
    let gone = write(None, UNPAID_LEAVE, None, Some(" ")).await.unwrap();
    assert_eq!(gone.description, None);
    w.db.drop_database().await;
}
