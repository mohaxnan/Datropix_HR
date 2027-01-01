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
            assert_eq!(parts[3].name_en.as_deref(), Some("Transport allowance"));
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
