//! What the insurance rates are made of (T-0291 S-A2, migration 0161): the ready versions have their split, a version entered with one
//! must add up, and a payslip says what each branch takes of the same two shares. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod group_world;

use group_world::{World, caller, locked, meta, world};
use kernel::{CivilDate, Money};

use payroll::gosi::{self, GosiBranch, GosiBranchRate, GosiRateInput, GosiRegime};
use payroll::payslips::Payslip;
use uuid::Uuid;

fn of(branch: GosiBranch, employee_rate_bp: i32, employer_rate_bp: i32) -> GosiBranchRate {
    GosiBranchRate {
        branch,
        employee_rate_bp,
        employer_rate_bp,
    }
}

/// 9.00 % + 0.75 % and 9.00 % + 0.75 % + 2.00 %.
fn usual() -> [GosiBranchRate; 3] {
    [
        of(GosiBranch::Annuities, 900, 900),
        of(GosiBranch::Saned, 75, 75),
        of(GosiBranch::Hazards, 0, 200),
    ]
}

/// The old law again from February with the same totals.
fn from_february(branches: Option<Vec<GosiBranchRate>>) -> GosiRateInput {
    GosiRateInput {
        regime: GosiRegime::SaudiLegacy,
        effective_from: CivilDate::from_ymd(2027, 2, 1).unwrap(),
        employee_rate_bp: 975,
        employer_rate_bp: 1_175,
        branches,
        min_wage: Money::from_halalas(150_000),
        max_wage: Money::from_halalas(4_500_000),
        counts_commission: None,
        note: None,
    }
}

async fn slip(w: &World, run: Uuid) -> Payslip {
    payroll::payslips::get(&w.module, &caller(&w.hr), run, w.people[0])
        .await
        .unwrap()
}

/// (branch, his part, the employer's part) in halalas.
fn parts(slip: &Payslip) -> Vec<(GosiBranch, i64, i64)> {
    let insurance = slip.social_insurance.as_ref().unwrap();
    let parts = insurance.branches.iter();
    parts
        .map(|one| {
            (
                one.branch,
                one.employee_share.halalas(),
                one.employer_share.halalas(),
            )
        })
        .collect()
}

/// (code, amount, rate) of every line: January and February pay the same for another number of days.
fn amounts(slip: &Payslip) -> Vec<(&str, i64, Option<i32>)> {
    let lines = slip.lines.iter();
    lines
        .map(|line| (line.code.as_str(), line.amount, line.rate_bp))
        .collect()
}

#[tokio::test]
async fn a_version_has_its_split_or_none_and_never_a_wrong_one() {
    let w = world().await;
    let me = caller(&w.owner);
    let ready = gosi::list(&w.module, &me).await.unwrap().items;
    assert!(!ready.is_empty());
    for rate in &ready {
        let split = rate.branches.as_ref().unwrap();
        let sums = split.iter().fold((0, 0), |(ee, er), one| {
            (ee + one.employee_rate_bp, er + one.employer_rate_bp)
        });
        assert_eq!(sums, (rate.employee_rate_bp, rate.employer_rate_bp));
    }

    let [annuities, saned, hazards] = usual();
    for (wrong, code) in [
        (vec![], "REQUIRED"),
        (vec![annuities, saned], "SUM_MISMATCH"),
        (vec![annuities, saned, hazards, saned], "DUPLICATE"),
        (vec![of(GosiBranch::Annuities, 975, 11_750)], "OUT_OF_RANGE"),
    ] {
        let error = gosi::create(&w.module, &me, &meta(), &from_february(Some(wrong)))
            .await
            .unwrap_err();
        let detail = &error.details[0];
        assert_eq!(
            (detail.field.as_str(), detail.code.as_str()),
            ("branches", code)
        );
    }
    let after = gosi::list(&w.module, &me).await.unwrap().items;
    assert_eq!(after.len(), ready.len(), "nothing of a refused one is kept");

    // Entered in any order, kept in one.
    let input = from_february(Some(vec![hazards, annuities, saned]));
    let made = gosi::create(&w.module, &me, &meta(), &input).await.unwrap();
    assert_eq!(made.branches.as_deref(), Some(&usual()[..]));
    let plain = GosiRateInput {
        effective_from: CivilDate::from_ymd(2027, 3, 1).unwrap(),
        ..from_february(None)
    };
    let made = gosi::create(&w.module, &me, &meta(), &plain).await.unwrap();
    assert_eq!(made.branches, None);
    w.db.drop_database().await;
}

/// 6 000.00: 585.00 and 705.00 as always, and what each branch takes of them. A version without a split changes no halala, and
/// no locked month.
#[tokio::test]
async fn a_payslip_says_what_each_branch_takes() {
    let w = world().await;
    let group = w.default_group().await;
    let january = w.open(group, "2027-01").await;
    locked(&w, january).await;
    let paid = slip(&w, january).await;
    let insurance = paid.social_insurance.as_ref().unwrap();
    assert_eq!(insurance.employee_share.halalas(), 58_500);
    assert_eq!(insurance.employer_share.halalas(), 70_500);
    assert_eq!(
        parts(&paid),
        [
            (GosiBranch::Annuities, 54_000, 54_000),
            (GosiBranch::Saned, 4_500, 4_500),
            (GosiBranch::Hazards, 0, 12_000),
        ]
    );

    gosi::create(&w.module, &caller(&w.owner), &meta(), &from_february(None))
        .await
        .unwrap();
    let february = w.open(group, "2027-02").await;
    w.calculate(february).await;
    let plain = slip(&w, february).await;
    assert_eq!(amounts(&plain), amounts(&paid));
    assert_eq!(parts(&plain), []);
    assert_eq!(slip(&w, january).await, paid);
    w.db.drop_database().await;
}

/// A payslip from before keeps no split: it says nothing about branches.
#[tokio::test]
async fn an_older_payslip_has_no_branches() {
    let w = world().await;
    let run = w.open(w.default_group().await, "2027-01").await;
    w.calculate(run).await;
    let now = slip(&w, run).await;
    let mut tx = w.db.migrator().begin().await.unwrap();
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(w.tenant.tenant_id.as_uuid().to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    let changed = sqlx::query(
        "UPDATE payroll_payslips SET facts = facts - 'gosi_branches' WHERE run_id = $1 AND facts ? 'gosi_branches'",
    )
    .bind(run)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(changed.rows_affected(), 3);
    let old = slip(&w, run).await;
    assert_eq!(parts(&old), []);
    assert_eq!(old.lines, now.lines);
    w.db.drop_database().await;
}
