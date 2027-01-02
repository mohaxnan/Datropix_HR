//! The switch of an entered addition or deduction in one pay group (T-0280, s3a-5) against a real PostgreSQL: the group wins
//! over the company both ways, for ready types and the company's own names, offered, typed and chosen; an open run keeps the
//! item on. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod group_world;

use PayItemKind::{Addition, Allowance, Deduction};
use group_world::{World, caller, group, meta, refused, world};
use kernel::{AppError, ErrorCode, Money};
use payroll::entry_names::{match_key, suggest};
use payroll::item_settings::{self, PayItemSetting, PayItemSettingInput};
use payroll::pay_groups::PayGroupMemberInput;
use payroll::pay_items::PayItemKind;
use payroll::runs::{EntryKind, RunEntry, RunEntryInput, RunEntryUpdate};
use uuid::Uuid;

const MONTH: &str = "2027-01";
const OWN: &str = "رسوم تجريبية";

/// States the switch on the version that stands, everything else as it is.
async fn switch(
    w: &World,
    item: (PayItemKind, &str),
    scope: Option<Uuid>,
    on: Option<bool>,
) -> Result<PayItemSetting, AppError> {
    let by = caller(&w.hr);
    let now = item_settings::get(&w.module, &by, item.0, item.1, scope)
        .await
        .unwrap();
    let input = PayItemSettingInput {
        expected_version: now.version,
        enabled: Some(on),
        ..Default::default()
    };
    item_settings::set(&w.module, &by, &meta(), item, scope, &input).await
}

fn entry(person: Uuid, kind: EntryKind, code: Option<&str>, name: Option<&str>) -> RunEntryInput {
    RunEntryInput {
        employee_id: person,
        kind,
        code: code.map(str::to_owned),
        name_ar: name.map(str::to_owned),
        name_en: None,
        amount: Some(Money::from_halalas(1_000)),
        overtime_minutes: None,
        days: None,
        note: Some("Synthetic reason".into()),
        idempotency_key: None,
        consent_on: None,
        payment_way: None,
        reason: None,
    }
}

async fn add(w: &World, run: Uuid, input: &RunEntryInput) -> Result<RunEntry, AppError> {
    payroll::runs::add_entry(&w.module, &caller(&w.hr), &meta(), run, input).await
}

async fn offered(w: &World, kind: EntryKind, scope: Option<Uuid>, code: &str) -> bool {
    let names = suggest(&w.module, &caller(&w.hr), kind, None, scope)
        .await
        .unwrap();
    names.items.iter().any(|name| name.code == code)
}

/// How the list of the items says that it stands for the group: in use, and as the company has it.
async fn listed(w: &World, kind: PayItemKind, group: Uuid, code: &str) -> (bool, bool) {
    let list = payroll::pay_items::list(&w.module, &caller(&w.hr), Some(kind), Some(group))
        .await
        .unwrap();
    let item = list.items.into_iter().find(|item| item.code == code);
    let state = item.unwrap().pay_group_setting.unwrap();
    (state.enabled, state.enabled_inherited)
}

/// A deduction the company named itself.
async fn own_name(w: &World) -> String {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let code = sqlx::query_scalar(
        "INSERT INTO payroll_entry_names (tenant_id, kind, name_ar, match_key) VALUES ($1, 'DEDUCTION', $2, $3) \
         RETURNING code",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(OWN)
    .bind(match_key(OWN))
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    code
}

/// Group A with E2 in it, its run and the run of the default group.
async fn two_runs(w: &World) -> (Uuid, Uuid, Uuid) {
    let a = group(w, "مجموعة أ").await;
    let place = PayGroupMemberInput {
        employee_id: w.people[1],
        from_month: MONTH.into(),
        expected_pay_group_id: None,
    };
    payroll::pay_groups::place(&w.module, &caller(&w.hr), &meta(), a, &place)
        .await
        .unwrap();
    let of_a = w.open(a, MONTH).await;
    let of_default = w.open(w.default_group().await, MONTH).await;
    (a, of_a, of_default)
}

#[tokio::test]
async fn the_group_wins_over_the_company_both_ways() {
    let w = world().await;
    let own = own_name(&w).await;
    let (a, of_a, of_default) = two_runs(&w).await;
    let (in_a, in_default) = (w.people[1], w.people[0]);
    for (kind, item, code, typed, problem) in [
        (EntryKind::Addition, Addition, "BONUS", "مكافأة", "code"),
        (
            EntryKind::Deduction,
            Deduction,
            own.as_str(),
            OWN,
            "name_ar",
        ),
        (
            EntryKind::Deduction,
            Deduction,
            "DED_READY_PENALTY",
            "خصم جزائي",
            "code",
        ),
    ] {
        let by_code = |person| entry(person, kind, Some(code), None);
        let by_name = |person| entry(person, kind, None, Some(typed));
        // Off in the group, on in the company.
        let off = switch(&w, (item, code), Some(a), Some(false))
            .await
            .unwrap();
        assert_eq!(
            (off.enabled, off.enabled_inherited, off.may_switch),
            (false, false, true)
        );
        assert!(!offered(&w, kind, Some(a), code).await, "{code}");
        assert!(offered(&w, kind, None, code).await, "{code}");
        assert_eq!(listed(&w, item, a, code).await, (false, false), "{code}");
        let answer = add(&w, of_a, &by_code(in_a)).await;
        refused(answer, ErrorCode::ValidationFailed, "code", "NAME_STOPPED");
        let answer = add(&w, of_a, &by_name(in_a)).await;
        refused(answer, ErrorCode::ValidationFailed, problem, "NAME_STOPPED");
        let kept = add(&w, of_default, &by_code(in_default)).await.unwrap();
        payroll::runs::delete_entry(
            &w.module,
            &caller(&w.hr),
            &meta(),
            of_default,
            kept.id,
            kept.version,
        )
        .await
        .unwrap();

        // Off in the company: a group that says nothing follows, one that says on keeps it.
        let follows = switch(&w, (item, code), Some(a), None).await.unwrap();
        assert!(follows.enabled && follows.enabled_inherited);
        switch(&w, (item, code), None, Some(false)).await.unwrap();
        let answer = add(&w, of_a, &by_code(in_a)).await;
        refused(answer, ErrorCode::ValidationFailed, "code", "NAME_STOPPED");
        switch(&w, (item, code), Some(a), Some(true)).await.unwrap();
        assert!(offered(&w, kind, Some(a), code).await, "{code}");
        assert!(!offered(&w, kind, None, code).await, "{code}");
        // The list of the items says for the group what its entries follow (s3l-2).
        assert_eq!(listed(&w, item, a, code).await, (true, false), "{code}");
        add(&w, of_a, &by_code(in_a)).await.unwrap();
        assert_eq!(add(&w, of_a, &by_name(in_a)).await.unwrap().code, code);
        let answer = add(&w, of_default, &by_code(in_default)).await;
        refused(answer, ErrorCode::ValidationFailed, "code", "NAME_STOPPED");
    }
    // Left out, the switch of the group would be cleared unsaid: refused, and it stays (q1023-1).
    let by = caller(&w.hr);
    let bonus = (Addition, "BONUS");
    let stands = item_settings::get(&w.module, &by, Addition, "BONUS", Some(a))
        .await
        .unwrap();
    assert!(stands.enabled && !stands.enabled_inherited);
    let unsaid: PayItemSettingInput =
        serde_json::from_value(serde_json::json!({ "expected_version": stands.version })).unwrap();
    assert_eq!(unsaid.enabled, None);
    let answer = item_settings::set(&w.module, &by, &meta(), bonus, Some(a), &unsaid).await;
    refused(answer, ErrorCode::ValidationFailed, "enabled", "REQUIRED");
    let now = item_settings::get(&w.module, &by, Addition, "BONUS", Some(a)).await;
    assert_eq!(now.unwrap(), stands);
    // Null is an answer: it follows the company, which has it off.
    let follow: PayItemSettingInput = serde_json::from_value(
        serde_json::json!({ "expected_version": stands.version, "enabled": null }),
    )
    .unwrap();
    assert_eq!(follow.enabled, Some(None));
    let answer = item_settings::set(&w.module, &by, &meta(), bonus, Some(a), &follow).await;
    refused(answer, ErrorCode::Conflict, "stopped", "IN_OPEN_RUN");
    // An allowance stands on the salaries of people: a group has no switch of it, and need not say so.
    let transport = item_settings::get(&w.module, &by, Allowance, "TRANSPORT", Some(a))
        .await
        .unwrap();
    let nothing = PayItemSettingInput {
        expected_version: transport.version,
        ..Default::default()
    };
    let item = (Allowance, "TRANSPORT");
    item_settings::set(&w.module, &by, &meta(), item, Some(a), &nothing)
        .await
        .unwrap();
    let answer = switch(&w, (Allowance, "TRANSPORT"), Some(a), Some(false)).await;
    refused(
        answer,
        ErrorCode::ValidationFailed,
        "enabled",
        "NOT_OFFERED",
    );
    w.db.drop_database().await;
}

#[tokio::test]
async fn an_open_run_keeps_the_item_on_where_the_switch_reaches_it() {
    let w = world().await;
    let (a, of_a, of_default) = two_runs(&w).await;
    let item = (Addition, "BONUS");
    let bonus = |person| entry(person, EntryKind::Addition, Some("BONUS"), None);
    let mine = add(&w, of_a, &bonus(w.people[1])).await.unwrap();
    add(&w, of_default, &bonus(w.people[0])).await.unwrap();
    let before = w.calculate(of_a).await;

    let error = switch(&w, item, Some(a), Some(false)).await.unwrap_err();
    let details: Vec<(&str, &str)> = error
        .details
        .iter()
        .map(|d| (d.field.as_str(), d.code.as_str()))
        .collect();
    let its_run = format!("open_run:{of_a}");
    assert_eq!(
        details,
        [("stopped", "IN_OPEN_RUN"), (its_run.as_str(), MONTH)]
    );

    // The company's switch reaches only the groups that follow it.
    switch(&w, item, Some(a), Some(true)).await.unwrap();
    let error = switch(&w, item, None, Some(false)).await.unwrap_err();
    assert_eq!(error.details.len(), 2, "{error:?}");
    assert_eq!(error.details[1].field, format!("open_run:{of_default}"));
    let others = payroll::runs::list_entries(&w.module, &caller(&w.hr), of_default)
        .await
        .unwrap();
    for one in others.items {
        payroll::runs::delete_entry(
            &w.module,
            &caller(&w.hr),
            &meta(),
            of_default,
            one.id,
            one.version,
        )
        .await
        .unwrap();
    }
    switch(&w, item, None, Some(false)).await.unwrap();
    // Following the company now would switch it off under his amount.
    let answer = switch(&w, item, Some(a), None).await;
    refused(answer, ErrorCode::Conflict, "stopped", "IN_OPEN_RUN");

    // No switch moved an amount or asked for a new calculation; the entry can still be changed.
    let after = w.run(of_a).await;
    assert_eq!(
        (after.net_total, after.needs_recalculation),
        (before.net_total, false)
    );
    let to = RunEntryUpdate {
        expected_version: mine.version,
        amount: Some(Money::from_halalas(2_000)),
        ..Default::default()
    };
    let by = caller(&w.hr);
    payroll::runs::update_entry(&w.module, &by, &meta(), of_a, mine.id, &to)
        .await
        .unwrap();
    w.db.drop_database().await;
}
