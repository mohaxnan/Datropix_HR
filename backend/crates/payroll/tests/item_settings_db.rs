//! The setting of a pay item for the company and for a pay group (T-0280 S3a, migration 0131): inheritance, version, what is
//! refused, circles, an allowance that a formula names, the check without saving, rights, audit, isolation. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod group_world;

use PayItemKind::{Addition, Allowance, Deduction};
use access::DefaultRole;
use group_world::{REGISTRY, World, caller, forbidden, group, member, meta, refused, world};
use kernel::{AppError, ErrorCode};
use payroll::formula::{Part, ProblemCode, Variable};
use payroll::item_settings::{
    self, FormulaCheck, FormulaCheckInput, PayItemSetting, PayItemSettingInput, PaymentWay,
};
use payroll::pay_items::{
    self, PayItem, PayItemCalculation, PayItemInput, PayItemKind, PayItemPatch,
};
use serde_json::json;
use uuid::Uuid;

const BAD: ErrorCode = ErrorCode::ValidationFailed;
const TRANSPORT: &str = "TRANSPORT";
const COMMISSION: &str = "COMMISSION_ALLOWANCE";

fn var(key: &str) -> Part {
    serde_json::from_value(json!({"type": "VARIABLE", "key": key.to_uppercase()})).unwrap()
}

fn item(code: &str) -> Part {
    serde_json::from_value(json!({"type": "ITEM", "code": code})).unwrap()
}

fn op(symbol: &str) -> Part {
    serde_json::from_value(json!({"type": "OPERATOR", "name": symbol})).unwrap()
}

fn number(value: &str) -> Part {
    serde_json::from_value(json!({"type": "NUMBER", "value": value})).unwrap()
}

fn text(value: &str) -> Part {
    serde_json::from_value(json!({"type": "TEXT", "value": value})).unwrap()
}

fn function(name: &str) -> Part {
    serde_json::from_value(json!({"type": "FUNCTION", "name": name})).unwrap()
}

fn json_part(kind: &str) -> Part {
    serde_json::from_value(json!({ "type": kind })).unwrap()
}

/// `code + 0`.
fn of(code: &str) -> Vec<Part> {
    vec![item(code), op("PLUS"), number("0")]
}

fn formula(parts: Vec<Part>) -> PayItemSettingInput {
    PayItemSettingInput {
        calculation: Some(PayItemCalculation::Formula),
        formula: Some(parts),
        ..Default::default()
    }
}

fn fixed() -> PayItemSettingInput {
    PayItemSettingInput {
        calculation: Some(PayItemCalculation::FixedAmount),
        ..Default::default()
    }
}

async fn get(w: &World, code: &str, scope: Option<Uuid>) -> PayItemSetting {
    item_settings::get(&w.module, &caller(&w.hr), Allowance, code, scope)
        .await
        .unwrap()
}

/// Saves on the version that stands; the company's switch stays as it is.
async fn save(
    w: &World,
    code: &str,
    scope: Option<Uuid>,
    input: PayItemSettingInput,
) -> Result<PayItemSetting, AppError> {
    let now = get(w, code, scope).await;
    let input = PayItemSettingInput {
        expected_version: now.version,
        // A pay group says that it follows.
        enabled: input
            .enabled
            .or(Some(scope.is_none().then_some(now.enabled))),
        ..input
    };
    set(w, (Allowance, code), scope, &input).await
}

async fn set(
    w: &World,
    item: (PayItemKind, &str),
    scope: Option<Uuid>,
    input: &PayItemSettingInput,
) -> Result<PayItemSetting, AppError> {
    item_settings::set(&w.module, &caller(&w.hr), &meta(), item, scope, input).await
}

async fn check(w: &World, code: &str, scope: Option<Uuid>, parts: Vec<Part>) -> FormulaCheck {
    let input = FormulaCheckInput {
        pay_group_id: scope,
        parts,
    };
    item_settings::check(&w.module, &caller(&w.hr), Allowance, code, &input)
        .await
        .unwrap()
}

async fn listed(w: &World, code: &str) -> PayItem {
    pay_items::list(&w.module, &caller(&w.hr), Some(Allowance), None)
        .await
        .unwrap()
        .items
        .into_iter()
        .find(|item| item.code == code)
        .unwrap()
}

async fn switch(w: &World, code: &str, stopped: bool) -> Result<PayItem, AppError> {
    let patch = PayItemPatch {
        expected_version: listed(w, code).await.version,
        stopped: Some(stopped),
        ..Default::default()
    };
    pay_items::update(&w.module, &caller(&w.hr), &meta(), Allowance, code, &patch).await
}

async fn allowance(w: &World, name_ar: &str) -> PayItem {
    let input = PayItemInput {
        kind: Allowance,
        name_ar: name_ar.into(),
        name_en: Some("Synthetic allowance".into()),
        description: None,
        legal_basis: None,
        legal_basis_note: None,
    };
    pay_items::create(&w.module, &caller(&w.hr), &meta(), &input)
        .await
        .unwrap()
}

fn details(error: &AppError) -> Vec<(&str, &str)> {
    error
        .details
        .iter()
        .map(|d| (d.field.as_str(), d.code.as_str()))
        .collect()
}

#[tokio::test]
async fn an_untouched_company_has_the_built_in_setting_and_a_group_follows_the_company() {
    let w = world().await;
    let a = group(&w, "مجموعة أ").await;
    for scope in [None, Some(a)] {
        let now = get(&w, TRANSPORT, scope).await;
        assert_eq!(
            (now.version, now.enabled, now.payment_way, now.calculation),
            (0, true, PaymentWay::InRun, PayItemCalculation::FixedAmount)
        );
        assert!(now.payment_way_inherited && now.calculation_inherited && now.formula.is_none());
        assert_eq!(
            (now.may_switch, now.enabled_inherited),
            (scope.is_none(), scope.is_some())
        );
    }
    let saved = save(&w, TRANSPORT, None, formula(vec![var("fixed_amount")]))
        .await
        .unwrap();
    assert_eq!((saved.version, saved.calculation_inherited), (1, false));
    assert_eq!(
        listed(&w, TRANSPORT).await.calculation,
        PayItemCalculation::Formula
    );
    let inherited = get(&w, TRANSPORT, Some(a)).await;
    assert_eq!(
        (
            inherited.version,
            inherited.calculation,
            inherited.calculation_inherited
        ),
        (0, PayItemCalculation::Formula, true)
    );
    assert_eq!(inherited.formula, saved.formula);
    // The group wins, and nobody else follows it.
    let own = save(&w, TRANSPORT, Some(a), fixed()).await.unwrap();
    assert_eq!(
        (
            own.version,
            own.calculation,
            own.calculation_inherited,
            own.formula
        ),
        (1, PayItemCalculation::FixedAmount, false, None)
    );
    let default = w.default_group().await;
    assert!(get(&w, TRANSPORT, Some(default)).await.formula.is_some());
    // Nothing stated again: back to the company.
    let back = save(&w, TRANSPORT, Some(a), Default::default())
        .await
        .unwrap();
    assert_eq!(
        (back.version, back.calculation, back.calculation_inherited),
        (2, PayItemCalculation::Formula, true)
    );
    w.db.drop_database().await;
}

#[tokio::test]
async fn one_version_covers_the_switch_too_and_the_same_again_changes_nothing() {
    let w = world().await;
    let input = PayItemSettingInput {
        enabled: Some(Some(true)),
        ..formula(vec![var("fixed_amount")])
    };
    let first = set(&w, (Allowance, TRANSPORT), None, &input).await.unwrap();
    refused(
        set(&w, (Allowance, TRANSPORT), None, &input).await,
        ErrorCode::Conflict,
        "expected_version",
        "STALE_VERSION",
    );
    let again = PayItemSettingInput {
        expected_version: first.version,
        ..input.clone()
    };
    assert_eq!(
        set(&w, (Allowance, TRANSPORT), None, &again).await.unwrap(),
        first
    );
    // Switched off on the page of the items: the setting that was read is an old one.
    switch(&w, TRANSPORT, true).await.unwrap();
    refused(
        set(&w, (Allowance, TRANSPORT), None, &again).await,
        ErrorCode::Conflict,
        "expected_version",
        "STALE_VERSION",
    );
    assert!(!get(&w, TRANSPORT, None).await.enabled);
    // And switched on here, it is on there, and the formula stays.
    let input = PayItemSettingInput {
        enabled: Some(Some(true)),
        ..formula(vec![var("fixed_amount")])
    };
    let on = save(&w, TRANSPORT, None, input).await.unwrap();
    assert!(on.enabled && on.formula.is_some());
    assert!(listed(&w, TRANSPORT).await.stopped_at.is_none());
    w.db.drop_database().await;
}

#[tokio::test]
async fn what_has_no_effect_is_refused() {
    let w = world().await;
    let a = group(&w, "مجموعة أ").await;
    let on = |input| PayItemSettingInput {
        enabled: Some(Some(true)),
        ..input
    };
    for (scope, input, field, code) in [
        (None, fixed(), "enabled", "REQUIRED"),
        (Some(a), on(fixed()), "enabled", "NOT_OFFERED"),
        (
            Some(a),
            PayItemSettingInput {
                payment_way: Some(PaymentWay::OutsideRun),
                ..Default::default()
            },
            "payment_way",
            "NOT_OFFERED",
        ),
        (
            Some(a),
            PayItemSettingInput {
                formula: None,
                ..formula(vec![])
            },
            "formula",
            "REQUIRED",
        ),
        (
            Some(a),
            PayItemSettingInput {
                formula: Some(vec![number("1")]),
                ..fixed()
            },
            "formula",
            "NOT_ALLOWED",
        ),
        (Some(a), formula(vec![]), "formula", "EMPTY"),
        (
            Some(a),
            formula(vec![var("fixed_amount"), op("TIMES"), var("full_package")]),
            "formula.2",
            "VARIABLE_NOT_ALLOWED",
        ),
        (Some(a), formula(of("NOBODY")), "formula.0", "UNKNOWN_ITEM"),
    ] {
        refused(
            set(&w, (Allowance, TRANSPORT), scope, &input).await,
            BAD,
            field,
            code,
        );
    }
    // A pay group always says the switch of an entered item; null follows the company.
    let follows = |input| PayItemSettingInput {
        enabled: Some(None),
        ..input
    };
    for (kind, code) in [(Addition, "BONUS"), (Deduction, "DAMAGE_OR_LOSS")] {
        refused(
            set(
                &w,
                (kind, code),
                Some(a),
                &follows(formula(vec![number("1")])),
            )
            .await,
            BAD,
            "calculation",
            "NOT_OFFERED",
        );
        let saved = set(&w, (kind, code), Some(a), &follows(fixed()))
            .await
            .unwrap();
        assert_eq!(
            saved.offered_calculations,
            [PayItemCalculation::FixedAmount]
        );
        let words = item_settings::words(&w.module, &caller(&w.hr), kind, code).await;
        refused(words, ErrorCode::Conflict, "code", "NO_FORMULA");
    }
    for code in ["BASIC", "OTHER"] {
        refused(
            set(&w, (Allowance, code), Some(a), &fixed()).await,
            ErrorCode::Conflict,
            "code",
            "CONTRACT_ITEM",
        );
        let words = item_settings::words(&w.module, &caller(&w.hr), Allowance, code).await;
        refused(words, ErrorCode::Conflict, "code", "CONTRACT_ITEM");
    }
    for answer in [
        set(&w, (Allowance, "NOBODY"), Some(a), &fixed()).await,
        set(
            &w,
            (Allowance, TRANSPORT),
            Some(Uuid::from_u128(7)),
            &fixed(),
        )
        .await,
    ] {
        assert_eq!(answer.unwrap_err().code, ErrorCode::NotFound);
    }
    w.db.drop_database().await;
}

/// Housing of the contract: a formula for the company and for a group, no switch, and it is part of the circles.
#[tokio::test]
async fn housing_has_a_formula_and_no_switch() {
    let w = world().await;
    let a = group(&w, "مجموعة أ").await;
    let now = get(&w, "HOUSING", None).await;
    assert!(now.enabled && !now.may_switch && now.version == 0);
    // What nobody stated is shown as the formula that says how the run pays it, for the salary too.
    for code in ["BASIC", "HOUSING"] {
        for scope in [None, Some(a)] {
            let shown = get(&w, code, scope).await;
            assert!(shown.calculation_inherited);
            assert_eq!(shown.calculation, PayItemCalculation::Formula);
            assert!(!shown.formula.unwrap().sentence.ar.is_empty());
        }
        assert_eq!(
            listed(&w, code).await.calculation,
            PayItemCalculation::Formula
        );
    }
    assert_eq!(
        get(&w, "BASIC", None).await.offered_calculations,
        [PayItemCalculation::Formula]
    );
    assert_eq!(
        now.offered_calculations,
        [PayItemCalculation::FixedAmount, PayItemCalculation::Formula]
    );
    let words = item_settings::words(&w.module, &caller(&w.hr), Allowance, "HOUSING")
        .await
        .unwrap();
    assert!(words.items.iter().all(|item| item.code != "HOUSING"));

    let by_days = vec![var("fixed_amount"), op("TIMES"), number("1.1")];
    let saved = save(&w, "HOUSING", None, formula(by_days)).await.unwrap();
    assert_eq!((saved.version, saved.calculation_inherited), (1, false));
    assert_eq!(
        listed(&w, "HOUSING").await.calculation,
        PayItemCalculation::Formula
    );
    let theirs = get(&w, "HOUSING", Some(a)).await;
    assert!(theirs.calculation_inherited && theirs.formula == saved.formula);
    let own = save(&w, "HOUSING", Some(a), formula(of(TRANSPORT)))
        .await
        .unwrap();
    assert!(!own.calculation_inherited);

    let off = PayItemSettingInput {
        enabled: Some(Some(false)),
        ..fixed()
    };
    refused(
        save(&w, "HOUSING", None, off).await,
        ErrorCode::Conflict,
        "code",
        "CONTRACT_ITEM",
    );
    assert_eq!(get(&w, "HOUSING", None).await.formula, saved.formula);
    // Its formula names transport in the group: a circle there, and transport stays on.
    let circle = save(&w, TRANSPORT, None, formula(of("HOUSING"))).await;
    assert!(details(&circle.unwrap_err()).contains(&("circle:HOUSING", "CIRCLE")));
    let kept = switch(&w, TRANSPORT, true).await.unwrap_err();
    assert_eq!(details(&kept)[0], ("stopped", "IN_FORMULA"));
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_circle_is_refused_for_the_company_and_for_every_group_it_reaches() {
    let w = world().await;
    w.commission_on().await;
    let (a, b) = (group(&w, "مجموعة أ").await, group(&w, "مجموعة ب").await);
    save(&w, TRANSPORT, None, formula(of(COMMISSION)))
        .await
        .unwrap();
    let error = save(&w, COMMISSION, None, formula(of(TRANSPORT)))
        .await
        .unwrap_err();
    assert_eq!(error.code, BAD);
    let found = details(&error);
    assert_eq!(found[0], ("formula", "CIRCLE"));
    for code in [TRANSPORT, COMMISSION] {
        let field = format!("circle:{code}");
        assert!(found.contains(&(field.as_str(), "CIRCLE")), "{found:?}");
    }
    // Also in a group that follows the company for the other one.
    refused(
        save(&w, COMMISSION, Some(b), formula(of(TRANSPORT))).await,
        BAD,
        "formula",
        "CIRCLE",
    );
    // The group gives the other one a fixed amount, so there is none there.
    save(&w, TRANSPORT, Some(a), fixed()).await.unwrap();
    save(&w, COMMISSION, Some(a), formula(of(TRANSPORT)))
        .await
        .unwrap();
    // To follow the company again would close it.
    refused(
        save(&w, TRANSPORT, Some(a), Default::default()).await,
        BAD,
        "formula",
        "CIRCLE",
    );
    // The company is free of it, the group is not: the answer names the group.
    save(&w, TRANSPORT, None, fixed()).await.unwrap();
    save(&w, TRANSPORT, Some(a), Default::default())
        .await
        .unwrap();
    let error = save(&w, TRANSPORT, None, formula(of(COMMISSION)))
        .await
        .unwrap_err();
    let field = format!("pay_group:{a}");
    assert!(
        details(&error).contains(&(field.as_str(), "CIRCLE")),
        "{error:?}"
    );
    let said = check(&w, TRANSPORT, Some(a), of(COMMISSION)).await;
    assert_eq!(said.problems[0].code, ProblemCode::Circle);
    assert_eq!(said.problems[0].items.len(), 2);
    assert!(check(&w, TRANSPORT, Some(b), of(COMMISSION)).await.valid);
    w.db.drop_database().await;
}

#[tokio::test]
async fn an_allowance_that_a_formula_names_stays() {
    let w = world().await;
    let a = group(&w, "مجموعة أ").await;
    let phone = allowance(&w, "بدل هاتف تجريبي").await;
    save(&w, TRANSPORT, Some(a), formula(of(&phone.code)))
        .await
        .unwrap();
    let scope = a.to_string();
    let expected = [
        ("stopped", "IN_FORMULA"),
        ("formula_of:TRANSPORT", scope.as_str()),
    ];
    assert_eq!(
        details(&switch(&w, &phone.code, true).await.unwrap_err()),
        expected
    );
    let off = PayItemSettingInput {
        enabled: Some(Some(false)),
        ..Default::default()
    };
    assert_eq!(
        details(&save(&w, &phone.code, None, off).await.unwrap_err()),
        expected
    );
    let gone = pay_items::delete(
        &w.module,
        &caller(&w.hr),
        &meta(),
        Allowance,
        &phone.code,
        phone.version,
    )
    .await;
    refused(gone, ErrorCode::Conflict, "code", "IN_FORMULA");
    // The database refuses it by itself.
    for statement in [
        "DELETE FROM payroll_allowances WHERE code = $1",
        "UPDATE payroll_allowances SET stopped_at = now() WHERE code = $1",
    ] {
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        let error = sqlx::query(statement)
            .bind(&phone.code)
            .execute(&mut *tx)
            .await
            .unwrap_err();
        assert_eq!(
            error.as_database_error().unwrap().code().as_deref(),
            Some("23503")
        );
    }
    // Out of the formula it is free; its own setting goes with it.
    save(&w, &phone.code, None, formula(vec![var("fixed_amount")]))
        .await
        .unwrap();
    save(&w, TRANSPORT, Some(a), fixed()).await.unwrap();
    // One that is off cannot be named.
    switch(&w, &phone.code, true).await.unwrap();
    refused(
        save(&w, TRANSPORT, Some(a), formula(of(&phone.code))).await,
        BAD,
        "formula.0",
        "ITEM_OFF",
    );
    let now = listed(&w, &phone.code).await;
    pay_items::delete(
        &w.module,
        &caller(&w.hr),
        &meta(),
        Allowance,
        &now.code,
        now.version,
    )
    .await
    .unwrap();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let left: i64 =
        sqlx::query_scalar("SELECT count(*) FROM payroll_item_settings WHERE item_code = $1")
            .bind(&phone.code)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(left, 0);
    drop(tx);
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_formula_is_checked_and_read_out_without_saving() {
    let w = world().await;
    let phone = allowance(&w, "بدل هاتف تجريبي").await;
    let words = item_settings::words(&w.module, &caller(&w.hr), Allowance, TRANSPORT)
        .await
        .unwrap();
    let offered: Vec<Variable> = words.variables.iter().map(|v| v.key).collect();
    assert_eq!(
        offered,
        [
            Variable::FixedAmount,
            Variable::BasicSalary,
            Variable::DaysInMonth,
            Variable::WorkingDays,
            Variable::VacationDays,
            Variable::DaysType,
            Variable::HoursInDay,
        ]
    );
    // Row s3a-8: the two that are about a leave paid ahead say so, and only they need to.
    for variable in &words.variables {
        let about_leave = matches!(variable.key, Variable::VacationDays | Variable::DaysType);
        assert_eq!(variable.description_ar.is_some(), about_leave);
        assert_eq!(variable.description_en.is_some(), about_leave);
    }
    for (key, value) in [
        ("vacation_days", number("0")),
        ("days_type", text("WORKING")),
    ] {
        let rule = vec![
            function("IF"),
            json_part("OPEN"),
            var(key),
            op("EQUAL"),
            value,
            json_part("COMMA"),
            number("1"),
            json_part("COMMA"),
            number("2"),
            json_part("CLOSE"),
        ];
        assert!(check(&w, TRANSPORT, None, rule).await.valid, "{key}");
    }
    let codes: Vec<&str> = words.items.iter().map(|i| i.code.as_str()).collect();
    assert!(codes.contains(&phone.code.as_str()) && codes.contains(&"HOUSING"));
    assert!(!codes.contains(&TRANSPORT) && !codes.contains(&"BASIC"));

    let good = vec![item(&phone.code), op("TIMES"), number("0.5")];
    let said = check(&w, TRANSPORT, None, good).await;
    assert!(said.valid && said.problems.is_empty());
    assert!(said.sentence.ar.contains("بدل هاتف تجريبي"));
    assert!(said.sentence.en.contains("Synthetic allowance"));
    let bad = vec![
        var("fixed_amount"),
        op("TIMES"),
        op("DIVIDED_BY"),
        var("days"),
    ];
    let said = check(&w, TRANSPORT, None, bad).await;
    assert!(!said.valid && !said.sentence.ar.is_empty());
    assert!(
        said.problems
            .iter()
            .all(|p| !p.text_ar.is_empty() && !p.text_en.is_empty())
    );
    assert_eq!(get(&w, TRANSPORT, None).await.version, 0);
    w.db.drop_database().await;
}

#[tokio::test]
async fn who_may_and_what_is_written_down_and_another_company_reaches_none_of_it() {
    let w = world().await;
    let a = group(&w, "مجموعة أ").await;
    save(&w, TRANSPORT, Some(a), formula(vec![var("fixed_amount")]))
        .await
        .unwrap();
    save(&w, TRANSPORT, Some(a), fixed()).await.unwrap();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let written: Vec<(serde_json::Value, serde_json::Value)> = sqlx::query_as(
        "SELECT before_data, after_data FROM audit_events WHERE action = 'payroll.pay_item_setting.update' ORDER BY occurred_at",
    )
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    drop(tx);
    assert_eq!(written.len(), 2);
    let (before, after) = &written[1];
    assert_eq!(before["calculation"], "FORMULA");
    assert!(before["formula"]["sentence"]["ar"].is_string());
    assert_eq!(after["calculation"], "FIXED_AMOUNT");
    assert_eq!(
        after["item"],
        json!({"kind": "ALLOWANCE", "code": TRANSPORT, "pay_group_id": a})
    );

    let parts = FormulaCheckInput {
        pay_group_id: None,
        parts: vec![number("1")],
    };
    for (role, reads, changes) in [
        (DefaultRole::Owner, true, true),
        (DefaultRole::HrOfficer, true, false),
        (DefaultRole::Manager, false, false),
        (DefaultRole::Employee, false, false),
    ] {
        let who = member(&w, role).await;
        let who = caller(&who);
        let read = item_settings::get(&w.module, &who, Allowance, TRANSPORT, Some(a)).await;
        let words = item_settings::words(&w.module, &who, Allowance, TRANSPORT).await;
        if reads {
            read.unwrap();
            words.unwrap();
        } else {
            forbidden(read, "read");
            forbidden(words, "words");
        }
        let now = get(&w, COMMISSION, Some(a)).await.version;
        let input = PayItemSettingInput {
            expected_version: now,
            ..fixed()
        };
        let item = (Allowance, COMMISSION);
        let saved = item_settings::set(&w.module, &who, &meta(), item, Some(a), &input).await;
        let checked = item_settings::check(&w.module, &who, Allowance, TRANSPORT, &parts).await;
        if changes {
            saved.unwrap();
            checked.unwrap();
        } else {
            forbidden(saved, "save");
            forbidden(checked, "check");
        }
    }

    save(&w, TRANSPORT, None, formula(vec![var("fixed_amount")]))
        .await
        .unwrap();
    let other =
        access::testing::tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger = access::testing::member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        other,
        DefaultRole::Owner,
    )
    .await;
    let stranger = caller(&stranger);
    let theirs = item_settings::get(&w.module, &stranger, Allowance, TRANSPORT, None)
        .await
        .unwrap();
    assert_eq!((theirs.version, theirs.formula), (0, None));
    let input = fixed();
    for answer in [
        item_settings::get(&w.module, &stranger, Allowance, TRANSPORT, Some(a)).await,
        item_settings::set(
            &w.module,
            &stranger,
            &meta(),
            (Allowance, TRANSPORT),
            Some(a),
            &input,
        )
        .await,
    ] {
        assert_eq!(answer.unwrap_err().code, ErrorCode::NotFound);
    }
    w.db.drop_database().await;
}
