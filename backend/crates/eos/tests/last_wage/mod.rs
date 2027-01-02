//! T-0280 S4a: the last wage counts every recurring allowance of the company's list valid on the last working day, in the
//! award, the leave balance, the compensation and the liability report. Synthetic data only.

use super::*;
use eos::wage::SettlementWagePart;

/// `amount` halalas a month of the allowance `code`, from `from` until `to` (inclusive).
async fn allowance(
    w: &World,
    employee: Uuid,
    (code, amount): (&str, i64),
    from: NaiveDate,
    to: Option<NaiveDate>,
) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO payroll_pay_components (tenant_id, employee_id, code, name_ar, name_en, amount, effective_from, \
         effective_to) VALUES ($1, $2, $3, 'بدل ' || $3, 'Allowance ' || $3, $4, $5, $6)",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(employee)
    .bind(code)
    .bind(amount)
    .bind(from)
    .bind(to)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

/// Hired 2024-12-11, so 2026-12-10 ends exactly two years of 365 days; 10,000.00 basic and 2,500.00 housing.
async fn two_years(w: &World, code: &str) -> Uuid {
    let hire = date(2024, 12, 11);
    let contract = ("INDEFINITE", hire);
    employee_with(w, code, hire, contract, (1_000_000, 250_000, 0)).await
}

async fn report(w: &World) -> Vec<eos::reporting::Liability> {
    let as_of = date(2026, 12, 10);
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let filter = people::reporting::RosterFilter {
        from: as_of,
        to: as_of,
        legal_entity_id: None,
        org_unit_id: None,
    };
    let all = people::insights::EmployeeScope::All;
    let roster = people::reporting::roster(&mut tx, &all, &filter)
        .await
        .unwrap();
    eos::reporting::liabilities(&mut tx, &roster, as_of)
        .await
        .unwrap()
        .items
}

fn amounts(settlement: &Settlement) -> Vec<(&str, i64)> {
    let parts: &[SettlementWagePart] = settlement.wage_parts.as_deref().unwrap();
    assert!(parts.iter().all(|part| part.in_award && part.in_leave));
    parts
        .iter()
        .map(|part| (part.code.as_str(), part.amount.halalas()))
        .collect()
}

#[tokio::test]
async fn every_allowance_valid_on_the_last_day_counts_once() {
    let w = world().await;
    let start = date(2024, 12, 11);
    let last = date(2026, 12, 10);
    let mut people = Vec::new();
    // 10,000 + 2,500 + 600 = 13,100.
    let transport = two_years(&w, "W1").await;
    allowance(&w, transport, ("TRANSPORT", 60_000), start, None).await;
    people.push((transport, 1_310_000));
    // Ended the day before the last one; ends on it; starts the day after.
    let ended = two_years(&w, "W2").await;
    let before = Some(date(2026, 12, 9));
    allowance(&w, ended, ("TRANSPORT", 60_000), start, before).await;
    people.push((ended, 1_250_000));
    let ends = two_years(&w, "W3").await;
    allowance(&w, ends, ("TRANSPORT", 60_000), start, Some(last)).await;
    people.push((ends, 1_310_000));
    let later = two_years(&w, "W4").await;
    let after = date(2026, 12, 11);
    allowance(&w, later, ("TRANSPORT", 60_000), after, None).await;
    people.push((later, 1_250_000));
    // Raised in the last month: the new amount, not both. A commission counts as well.
    let raised = two_years(&w, "W5").await;
    let old = Some(date(2026, 12, 5));
    allowance(&w, raised, ("TRANSPORT", 60_000), start, old).await;
    let new = date(2026, 12, 6);
    allowance(&w, raised, ("TRANSPORT", 75_000), new, None).await;
    let commission = ("COMMISSION_ALLOWANCE", 40_000);
    allowance(&w, raised, commission, start, None).await;
    people.push((raised, 1_365_000));

    let liabilities = report(&w).await;
    for (employee_id, wage) in people {
        let settlement = settle(&w, employee_id, TerminationType::ContractEnd).await;
        assert_eq!(settlement.wage_base.halalas(), wage);
        let sum: i64 = amounts(&settlement).iter().map(|part| part.1).sum();
        assert_eq!(sum, wage);
        // Two years at half a month each.
        assert_eq!(settlement.service_days, 730);
        assert_eq!(settlement.award_amount.halalas(), wage);
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        let days = leave::payroll::annual_days(&mut tx, employee_id, last)
            .await
            .unwrap()
            .unwrap();
        tx.commit().await.unwrap();
        assert!(days.exact > 0);
        let paid = eos::rules::mul_div(wage.into(), days.exact.into(), 30 * 36_500);
        assert_eq!(settlement.leave_encashment.halalas(), paid);
        let leave = line(&settlement, "LEAVE_ENCASHMENT").unwrap();
        assert_eq!(leave.wage_base, Some(wage));
        // The report of the liabilities agrees to the halala.
        let owed = liabilities
            .iter()
            .find(|item| item.employee_id == employee_id)
            .unwrap();
        assert_eq!(
            (owed.wage_base, owed.award, owed.leave_encashment),
            (wage, wage, paid)
        );
        if employee_id == raised {
            assert_eq!(
                amounts(&settlement),
                [
                    ("BASIC", 1_000_000),
                    ("HOUSING", 250_000),
                    ("COMMISSION_ALLOWANCE", 40_000),
                    ("TRANSPORT", 75_000)
                ]
            );
            let parts = settlement.wage_parts.as_ref().unwrap();
            assert_eq!(parts[0].name_ar, None);
            // The name the company's list has for it now.
            assert_eq!(parts[3].name_en.as_deref(), Some("Transportation"));
        }
    }
    w.db.drop_database().await;
}

/// Art. 77: 2 years × 15 days are less than two months, so two months of the full wage.
#[tokio::test]
async fn the_compensation_is_worked_out_from_the_full_wage() {
    let w = world().await;
    let worker = two_years(&w, "W1").await;
    allowance(&w, worker, ("TRANSPORT", 60_000), date(2026, 1, 1), None).await;
    let settlement = settle(&w, worker, TerminationType::Art77Unlawful).await;
    assert_eq!(settlement.compensation.halalas(), 2 * 1_310_000);
    w.db.drop_database().await;
}

/// The row as the release before wrote it: the contract's three amounts only, and no parts.
async fn as_before(w: &World, id: Uuid) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE eos_settlements SET wage_base = 1250000, calculation = calculation - 'wage_parts' WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn a_draft_of_before_asks_for_a_new_calculation_and_a_confirmed_one_stays() {
    let w = world().await;
    let hr = caller(&w.hr);
    let start = date(2024, 12, 11);
    let code = settlements::WAGE_CHANGED;
    let worker = two_years(&w, "W1").await;
    allowance(&w, worker, ("TRANSPORT", 60_000), start, None).await;
    let draft = settle(&w, worker, TerminationType::ContractEnd).await;
    assert!(!warned(&draft, code));
    as_before(&w, draft.id).await;
    let read = settlements::get(&w.eos, &hr, draft.id).await.unwrap();
    assert!(warned(&read, code) && read.wage_parts.is_none());
    let paper = settlements::document(&w.eos, &hr, draft.id).await.unwrap();
    assert!(warned(&paper.settlement, code));
    let terms = RecalculateInput::default();
    let again = settlements::recalculate(&w.eos, &hr, &meta(), draft.id, &terms)
        .await
        .unwrap();
    assert_eq!(again.wage_base.halalas(), 1_310_000);
    let read = settlements::get(&w.eos, &hr, draft.id).await.unwrap();
    assert!(!warned(&read, code));

    // Confirmed with the lower wage: it says what it said, and nothing of it moves.
    let worker = two_years(&w, "W2").await;
    allowance(&w, worker, ("TRANSPORT", 60_000), start, None).await;
    let old = settle(&w, worker, TerminationType::ContractEnd).await;
    as_before(&w, old.id).await;
    confirm_row(&w, old.id).await;
    let read = settlements::get(&w.eos, &hr, old.id).await.unwrap();
    assert!(!warned(&read, code) && read.wage_parts.is_none());
    assert_eq!(read.wage_base.halalas(), 1_250_000);
    assert_eq!(read.net_amount, old.net_amount);
    // Without such an allowance a row of before has nothing to say.
    let worker = two_years(&w, "W3").await;
    let plain = settle(&w, worker, TerminationType::ContractEnd).await;
    as_before(&w, plain.id).await;
    let read = settlements::get(&w.eos, &hr, plain.id).await.unwrap();
    assert!(!warned(&read, code));
    w.db.drop_database().await;
}

/// "FIXED_AMOUNT * 2": a word with a colon is an item, one of capitals a variable.
fn formula(text: &str) -> serde_json::Value {
    let part = |word: &str| match word {
        "*" => serde_json::json!({"type": "OPERATOR", "name": "TIMES"}),
        "/" => serde_json::json!({"type": "OPERATOR", "name": "DIVIDED_BY"}),
        _ if word.starts_with(|c: char| c.is_ascii_digit()) => {
            serde_json::json!({"type": "NUMBER", "value": word})
        }
        _ => match word.strip_prefix(':') {
            Some(code) => serde_json::json!({"type": "ITEM", "code": code}),
            None => serde_json::json!({"type": "VARIABLE", "key": word}),
        },
    };
    text.split_whitespace().map(part).collect()
}

/// The formula of the allowance `code` for the company, or for `group`.
async fn rule(w: &World, group: Option<Uuid>, code: &str, text: &str) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO payroll_item_settings (tenant_id, pay_group_id, item_kind, item_code, calculation, formula) \
         VALUES ($1, $2, 'ALLOWANCE', $3, 'FORMULA', $4) \
         ON CONFLICT ON CONSTRAINT payroll_item_settings_scope DO UPDATE SET formula = EXCLUDED.formula",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(group)
    .bind(code)
    .bind(formula(text))
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

/// What a formula gives for a full month counts: housing of 1,500 in the contract times 2 is 3,000 in the award, the leave
/// balance, the compensation and the report. Housing never falls below the contract.
#[tokio::test]
async fn an_amount_with_a_formula_counts_what_a_full_month_gives() {
    let w = world().await;
    let hire = date(2024, 12, 11);
    let new = async |code: &str| {
        let pay = (1_000_000, 150_000, 0);
        employee_with(&w, code, hire, ("INDEFINITE", hire), pay).await
    };
    let worker = new("W1").await;
    allowance(&w, worker, ("TRANSPORT", 60_000), hire, None).await;
    rule(&w, None, "HOUSING", "FIXED_AMOUNT * 2").await;
    // By the days of the month: a full month whatever his last day is.
    let by_days = "FIXED_AMOUNT / DAYS_IN_MONTH * WORKING_DAYS";
    rule(&w, None, "TRANSPORT", by_days).await;
    let parts = [
        ("BASIC", 1_000_000),
        ("HOUSING", 300_000),
        ("TRANSPORT", 60_000),
    ];
    let wage = 1_360_000;
    let settlement = settle(&w, worker, TerminationType::ContractEnd).await;
    assert_eq!(amounts(&settlement), parts);
    assert_eq!(settlement.wage_base.halalas(), wage);
    assert_eq!(settlement.award_amount.halalas(), wage);
    let leave = line(&settlement, "LEAVE_ENCASHMENT").unwrap();
    assert_eq!(leave.wage_base, Some(wage));
    let dismissed = new("W2").await;
    let two_months = settle(&w, dismissed, TerminationType::Art77Unlawful).await;
    assert_eq!(two_months.compensation.halalas(), 2 * 1_300_000);
    let wage_of = |items: &[eos::reporting::Liability], id: Uuid| {
        let item = items.iter().find(|item| item.employee_id == id).unwrap();
        (item.wage_base, item.warnings.clone())
    };
    assert_eq!(wage_of(&report(&w).await, worker), (wage, vec![]));

    // The formula of his pay group wins; the others keep that of the company.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let group: Uuid = sqlx::query_scalar(
        "INSERT INTO payroll_pay_groups (tenant_id, legal_entity_id, name_ar, name_en) \
         SELECT tenant_id, legal_entity_id, 'مجموعة', 'Group' FROM employees WHERE id = $1 RETURNING id",
    )
    .bind(worker)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO payroll_pay_group_members (tenant_id, employee_id, legal_entity_id, pay_group_id, from_month) \
         SELECT tenant_id, id, legal_entity_id, $2, DATE '2026-01-01' FROM employees WHERE id = $1",
    )
    .bind(worker)
    .bind(group)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    rule(&w, Some(group), "HOUSING", "FIXED_AMOUNT * 3").await;
    let items = report(&w).await;
    assert_eq!(wage_of(&items, worker).0, wage + 150_000);
    assert_eq!(wage_of(&items, dismissed).0, 1_300_000);
    // The draft was calculated with the formula of before.
    let hr = caller(&w.hr);
    let read = settlements::get(&w.eos, &hr, settlement.id).await.unwrap();
    assert!(warned(&read, settlements::WAGE_CHANGED));
    // Less than the contract: the contract.
    rule(&w, Some(group), "HOUSING", "FIXED_AMOUNT / 2").await;
    assert_eq!(wage_of(&report(&w).await, worker).0, 1_210_000);
    w.db.drop_database().await;
}

/// A formula that cannot be worked out never counts as nothing: the draft says so, and the settlement is not sent.
#[tokio::test]
async fn a_stopped_formula_stops_the_settlement() {
    let w = world().await;
    let hr = caller(&w.hr);
    let code = settlements::FORMULA_STOPPED;
    let worker = two_years(&w, "W1").await;
    allowance(&w, worker, ("TRANSPORT", 60_000), date(2024, 12, 11), None).await;
    // His contract has no other allowances.
    rule(&w, None, "TRANSPORT", "FIXED_AMOUNT / :OTHER").await;
    let draft = settle(&w, worker, TerminationType::ContractEnd).await;
    assert!(warned(&draft, code));
    assert_eq!(draft.wage_base.halalas(), 1_310_000);
    let parts = draft.wage_parts.as_ref().unwrap();
    assert!(parts[2].formula_stopped && !parts[1].formula_stopped);
    let item = report(&w).await.remove(0);
    assert_eq!((item.wage_base, item.warnings), (1_310_000, vec![code]));
    let error = settlements::submit(&w.eos, &hr, &meta(), draft.id)
        .await
        .unwrap_err();
    refused(&error, ErrorCode::Conflict, "wage", code);
    let read = settlements::get(&w.eos, &hr, draft.id).await.unwrap();
    assert_eq!(read.status, SettlementStatus::Draft);

    // Corrected: the draft asks for a new calculation, and is sent.
    rule(&w, None, "TRANSPORT", "FIXED_AMOUNT * 2").await;
    let read = settlements::get(&w.eos, &hr, draft.id).await.unwrap();
    assert!(warned(&read, settlements::WAGE_CHANGED));
    let sent = settlements::submit(&w.eos, &hr, &meta(), draft.id)
        .await
        .unwrap();
    assert_eq!(sent.wage_base.halalas(), 1_370_000);
    assert!(!warned(&sent, code));
    w.db.drop_database().await;
}

/// A formula changed after the sending moves nothing: the settlement keeps the amounts it was sent with, waiting and
/// confirmed (ADR-0018, point 7).
#[tokio::test]
async fn a_sent_settlement_keeps_its_formulas() {
    let w = world().await;
    let hr = caller(&w.hr);
    let worker = two_years(&w, "W1").await;
    allowance(&w, worker, ("TRANSPORT", 60_000), date(2024, 12, 11), None).await;
    rule(&w, None, "TRANSPORT", "FIXED_AMOUNT * 2").await;
    let draft = settle(&w, worker, TerminationType::ContractEnd).await;
    let sent = settlements::submit(&w.eos, &hr, &meta(), draft.id)
        .await
        .unwrap();
    assert_eq!(sent.wage_base.halalas(), 1_370_000);
    let part = sent.wage_parts.as_ref().unwrap().last().unwrap();
    assert_eq!(part.entered.halalas(), 60_000);
    assert_eq!(part.amount.halalas(), 120_000);

    let same = async || {
        let read = settlements::get(&w.eos, &hr, draft.id).await.unwrap();
        assert_eq!(read.wage_parts, sent.wage_parts);
        assert_eq!(read.wage_base, sent.wage_base);
        assert_eq!(read.lines, sent.lines);
        assert_eq!(read.net_amount, sent.net_amount);
        assert!(!warned(&read, settlements::WAGE_CHANGED));
    };
    rule(&w, None, "TRANSPORT", "FIXED_AMOUNT * 5").await;
    rule(&w, None, "HOUSING", "FIXED_AMOUNT * 2").await;
    same().await;
    // One that stops now does not reach back either.
    rule(&w, None, "TRANSPORT", "FIXED_AMOUNT / :OTHER").await;
    same().await;
    confirm_row(&w, draft.id).await;
    same().await;
    w.db.drop_database().await;
}

/// No contract on the last working day is not a wage of 0: the draft says so and is not sent.
#[tokio::test]
async fn without_a_contract_nothing_is_sent() {
    let w = world().await;
    // His only contract starts after the last day, 2026-12-10.
    let later = ("INDEFINITE", date(2026, 12, 20));
    let pay = (1_000_000, 250_000, 0);
    let worker = employee_with(&w, "W1", date(2024, 12, 11), later, pay).await;
    let draft = settle(&w, worker, TerminationType::ContractEnd).await;
    let code = settlements::NO_CONTRACT;
    assert!(warned(&draft, code));
    let error = settlements::submit(&w.eos, &caller(&w.hr), &meta(), draft.id)
        .await
        .unwrap_err();
    refused(&error, ErrorCode::Conflict, "wage", code);
    w.db.drop_database().await;
}

async fn status(w: &World, id: Uuid, status: &'static str) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE eos_settlements SET status = $2 WHERE id = $1")
        .bind(id)
        .bind(status)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

/// q1006-3: two rows of one code whose dates overlap are one part with their sum, and a second one added after the
/// sending is noticed.
#[tokio::test]
async fn overlapping_rows_of_one_allowance_add_up() {
    let w = world().await;
    let hr = caller(&w.hr);
    let worker = two_years(&w, "W1").await;
    let start = date(2024, 12, 11);
    allowance(&w, worker, ("TRANSPORT", 60_000), start, None).await;
    let draft = settle(&w, worker, TerminationType::ContractEnd).await;
    let sent = settlements::submit(&w.eos, &hr, &meta(), draft.id)
        .await
        .unwrap();
    assert!(!warned(&sent, settlements::WAGE_CHANGED));
    allowance(&w, worker, ("TRANSPORT", 10_000), date(2026, 6, 1), None).await;
    let read = settlements::get(&w.eos, &hr, draft.id).await.unwrap();
    assert!(warned(&read, settlements::WAGE_CHANGED));
    assert_eq!(read.wage_base, sent.wage_base);

    status(&w, draft.id, "DRAFT").await;
    let terms = RecalculateInput::default();
    let again = settlements::recalculate(&w.eos, &hr, &meta(), draft.id, &terms)
        .await
        .unwrap();
    assert_eq!(again.wage_base.halalas(), 1_320_000);
    let parts = again.wage_parts.unwrap();
    let own: Vec<_> = parts.iter().filter(|p| p.code == "TRANSPORT").collect();
    assert_eq!(own.len(), 1);
    assert_eq!(own[0].entered.halalas(), 70_000);
    w.db.drop_database().await;
}

/// q1006-4: one sent before the parts were kept, whose award wage is right and the wage of its leave balance is not.
#[tokio::test]
async fn a_sent_one_without_parts_compares_every_wage() {
    let w = world().await;
    let hr = caller(&w.hr);
    let worker = two_years(&w, "W1").await;
    annual_balance(&w, worker, 1_000, 0).await;
    let draft = settle(&w, worker, TerminationType::ContractEnd).await;
    assert!(line(&draft, "LEAVE_ENCASHMENT").is_some());
    as_before(&w, draft.id).await;
    let code = settlements::WAGE_CHANGED;
    let read = settlements::get(&w.eos, &hr, draft.id).await.unwrap();
    assert!(!warned(&read, code));
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "UPDATE eos_settlements SET calculation = jsonb_set(calculation, '{lines}', (SELECT jsonb_agg(CASE WHEN \
         l ->> 'code' = 'LEAVE_ENCASHMENT' THEN l || '{\"wage_base\": 1000000}' ELSE l END) \
         FROM jsonb_array_elements(calculation -> 'lines') l)) WHERE id = $1",
    )
    .bind(draft.id)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    // The database keeps the amounts of a sent one, so it is sent after that.
    status(&w, draft.id, "PENDING_APPROVAL").await;
    let read = settlements::get(&w.eos, &hr, draft.id).await.unwrap();
    assert!(warned(&read, code));
    assert_eq!(read.wage_base.halalas(), 1_250_000);
    w.db.drop_database().await;
}

/// q1010-5: the parts of a settlement are compared by code, so another order is no other wage.
#[tokio::test]
async fn the_order_of_the_parts_says_nothing() {
    let w = world().await;
    let hr = caller(&w.hr);
    let worker = two_years(&w, "W1").await;
    let start = date(2024, 12, 11);
    allowance(&w, worker, ("TRANSPORT", 60_000), start, None).await;
    allowance(&w, worker, ("FOOD", 30_000), start, None).await;
    let draft = settle(&w, worker, TerminationType::ContractEnd).await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "UPDATE eos_settlements SET calculation = jsonb_set(calculation, '{wage_parts}', (SELECT jsonb_agg(p ORDER BY n DESC) \
         FROM jsonb_array_elements(calculation -> 'wage_parts') WITH ORDINALITY AS one (p, n))) WHERE id = $1",
    )
    .bind(draft.id)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let code = settlements::WAGE_CHANGED;
    let read = settlements::get(&w.eos, &hr, draft.id).await.unwrap();
    assert_ne!(read.wage_parts, draft.wage_parts);
    assert!(!warned(&read, code));
    status(&w, draft.id, "PENDING_APPROVAL").await;
    let read = settlements::get(&w.eos, &hr, draft.id).await.unwrap();
    assert!(!warned(&read, code));
    w.db.drop_database().await;
}

/// As `people::employees::update` writes a move.
async fn move_to(w: &World, employee: Uuid, entity: Uuid, on: NaiveDate) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO employment_events (tenant_id, employee_id, event_type, effective_date, changes) \
         SELECT tenant_id, id, 'TRANSFER', $3, jsonb_build_array(jsonb_build_object('field', 'legal_entity_id', \
           'before', legal_entity_id, 'after', $2::uuid)) FROM employees WHERE id = $1",
    )
    .bind(employee)
    .bind(entity)
    .bind(on)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query("UPDATE employees SET legal_entity_id = $2 WHERE id = $1")
        .bind(employee)
        .bind(entity)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

async fn pay_group(w: &World, entity: Uuid, default: bool) -> Uuid {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let id = sqlx::query_scalar(
        "INSERT INTO payroll_pay_groups (tenant_id, legal_entity_id, name_ar, is_default) \
         VALUES ($1, $2, CASE WHEN $3 THEN 'الافتراضية' ELSE 'مجموعة' END, $3) RETURNING id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(entity)
    .bind(default)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

async fn place(w: &World, employee: Uuid, (entity, group): (Uuid, Uuid), from: NaiveDate) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO payroll_pay_group_members (tenant_id, employee_id, legal_entity_id, pay_group_id, from_month) \
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(employee)
    .bind(entity)
    .bind(group)
    .bind(from)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

/// q1125-6, q1125-7: the wage is worked out with the formulas of the group he was in on his last working day, 2026-12-10, in his legal
/// entity of that day. A move after it changes nothing, also when he is placed in a group of the new one from the same month on.
#[tokio::test]
async fn a_move_after_the_last_day_changes_no_wage() {
    let w = world().await;
    let hr = caller(&w.hr);
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let other: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة أخرى', 'Synthetic Two') RETURNING id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    // The housing of 2,500.00 times 2 and 3 in the first legal entity, times 4 and 5 in the other.
    let old = (w.entity, pay_group(&w, w.entity, false).await);
    let new = (other, pay_group(&w, other, false).await);
    let old_default = pay_group(&w, w.entity, true).await;
    let new_default = pay_group(&w, other, true).await;
    for (group, text) in [
        (old_default, "FIXED_AMOUNT * 2"),
        (old.1, "FIXED_AMOUNT * 3"),
        (new_default, "FIXED_AMOUNT * 4"),
        (new.1, "FIXED_AMOUNT * 5"),
    ] {
        rule(&w, Some(group), "HOUSING", text).await;
    }
    let (after, on, before) = (date(2026, 12, 11), date(2026, 12, 10), date(2026, 12, 9));
    let (january, december) = (date(2026, 1, 1), date(2026, 12, 1));
    // Moved on, in a group of the first before, in a group of the other from December on, the housing that counts.
    for (code, moved, was_placed, is_placed, times) in [
        ("M1", after, false, false, 2),
        ("M2", after, true, false, 3),
        ("M3", after, false, true, 2),
        ("M4", after, true, true, 3),
        ("M5", on, true, false, 4),
        ("M6", before, true, false, 4),
        ("M7", before, true, true, 5),
    ] {
        let worker = two_years(&w, code).await;
        if was_placed {
            place(&w, worker, old, january).await;
        }
        let draft = settle(&w, worker, TerminationType::ContractEnd).await;
        let stayed = if was_placed { 3 } else { 2 };
        let wage = |times: i64| 1_000_000 + times * 250_000;
        assert_eq!(draft.wage_base.halalas(), wage(stayed), "{code}");

        move_to(&w, worker, other, moved).await;
        if is_placed {
            place(&w, worker, new, december).await;
        }
        let read = settlements::get(&w.eos, &hr, draft.id).await.unwrap();
        let changed = warned(&read, settlements::WAGE_CHANGED);
        assert_eq!(changed, times != stayed, "{code}");
        let terms = RecalculateInput::default();
        let again = settlements::recalculate(&w.eos, &hr, &meta(), draft.id, &terms)
            .await
            .unwrap();
        assert_eq!(again.wage_base.halalas(), wage(times), "{code}");
        assert_eq!(again.award_amount.halalas(), wage(times), "{code}");
        let owed = report(&w).await;
        let owed = owed.iter().find(|item| item.employee_id == worker).unwrap();
        assert_eq!((owed.wage_base, owed.award), (wage(times), wage(times)));
        // The employer on the paper is that of the same day.
        let paper = settlements::document(&w.eos, &hr, draft.id).await.unwrap();
        let employer = if moved > on {
            "Synthetic Co"
        } else {
            "Synthetic Two"
        };
        assert_eq!(paper.legal_entity.name_en, employer, "{code}");
    }
    w.db.drop_database().await;
}
