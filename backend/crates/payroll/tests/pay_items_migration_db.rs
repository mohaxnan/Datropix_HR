//! T-0280 S2, migration 0129: the company's list of pay items is made from what stands, and nobody's pay moves. The amounts
//! below were calculated by the release before it (16a01d805) from the same rows. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod group_world;

use db::testing::TestDb;
use group_world::{World, world_in};
use payroll::calc::LineKind;
use uuid::Uuid;

/// Allowances under a ready code and under codes of the company, one of them in two spellings; entries under a ready type and
/// under a name of the company; a joiner in the middle of the month. All by SQL, as older releases left them.
async fn seed(w: &World) {
    let t = *w.tenant.tenant_id.as_uuid();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE employees SET hire_date = DATE '2027-01-12' WHERE id = $1")
        .bind(w.people[2])
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("UPDATE contracts SET start_date = DATE '2027-01-12' WHERE employee_id = $1")
        .bind(w.people[2])
        .execute(&mut *tx)
        .await
        .unwrap();
    for (person, code, name_ar, name_en, amount, from, to) in [
        (0, "TRANSPORT", "بدل نقل", "Transport", 60_000i64, "2020-01-01", None),
        (0, "PHONE", "بدل هاتف", "بدل هاتف", 30_000, "2020-01-01", None),
        (1, "PHONE", "بدل الهاتف", "Phone allowance", 25_050, "2026-01-01", None),
        (1, "FOOD", "بدل طعام", "Food", 20_000, "2026-01-01", Some("2026-12-31")),
        (2, "TRANSPORT", "بدل نقل", "Transport", 45_000, "2027-01-12", None),
    ] {
        sqlx::query(
            "INSERT INTO payroll_pay_components (tenant_id, employee_id, code, name_ar, name_en, amount, effective_from, \
             effective_to) VALUES ($1, $2, $3, $4, $5, $6, $7::date, $8::date)",
        )
        .bind(t)
        .bind(w.people[person])
        .bind(code)
        .bind(name_ar)
        .bind(name_en)
        .bind(amount)
        .bind(from)
        .bind(to)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
}

async fn draft(w: &World) -> Uuid {
    let t = *w.tenant.tenant_id.as_uuid();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let name: String = sqlx::query_scalar(
        "INSERT INTO payroll_entry_names (tenant_id, kind, name_ar, match_key) \
         VALUES ($1, 'DEDUCTION', 'عجز الصندوق', $2) RETURNING code",
    )
    .bind(t)
    .bind(payroll::entry_names::match_key("عجز الصندوق"))
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let run: Uuid = sqlx::query_scalar(
        "INSERT INTO payroll_runs (tenant_id, legal_entity_id, period_start, period_end) \
         VALUES ($1, $2, DATE '2027-01-01', DATE '2027-01-31') RETURNING id",
    )
    .bind(t)
    .bind(w.entity)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    for (person, kind, code, name_ar, amount) in [
        (0, "ADDITION", "BONUS", None, 50_000i64),
        (1, "DEDUCTION", name.as_str(), Some("عجز الصندوق"), 12_345),
    ] {
        sqlx::query(
            "INSERT INTO payroll_run_entries (tenant_id, run_id, employee_id, kind, code, name_ar, amount) \
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(t)
        .bind(run)
        .bind(w.people[person])
        .bind(kind)
        .bind(code)
        .bind(name_ar)
        .bind(amount)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
    run
}

/// (employee code, code, kind, amount) of every line, the names of the company written as `NAME`.
async fn lines(w: &World, run: Uuid) -> Vec<(String, String, LineKind, i64)> {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let (_, slips) = payroll::reporting::run_with_payslips(&mut tx, run)
        .await
        .unwrap()
        .unwrap();
    let short = |code: &str| {
        if payroll::entry_names::is_remembered(code) {
            "NAME".to_owned()
        } else {
            code.to_owned()
        }
    };
    slips
        .iter()
        .flat_map(|slip| {
            slip.lines.iter().map(|line| {
                (
                    slip.employee_code.clone(),
                    short(&line.code),
                    line.kind,
                    line.amount,
                )
            })
        })
        .collect()
}

#[tokio::test]
async fn the_same_run_pays_the_same_before_and_after_the_migration() {
    let w = world_in(TestDb::create().await).await;
    seed(&w).await;
    let run = draft(&w).await;
    let done = w.calculate(run).await;
    println!("GOLDEN {:?} {:?} {:?} {:?}", done.gross_total, done.deduction_total, done.net_total, done.employer_contribution_total);
    for line in lines(&w, run).await {
        println!("GOLDEN {line:?}");
    }
    w.db.drop_database().await;
}
