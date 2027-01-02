//! The annual ticket policy (T-0282, migration 0133): what a company finds and saves, costs per nationality, two people at
//! once, rights, audit, tenant isolation and what the database refuses. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod group_world;

use access::{Caller, DefaultRole};
use group_world::{World, caller, forbidden, member, meta, refused, world};
use kernel::{AppError, ErrorCode, Money};
use payroll::ticket_policy::{
    self, TicketCost, TicketCostInput, TicketPayment, TicketPolicy, TicketPolicyInput,
};

fn policy(pays: TicketPayment, family: Option<i32>, version: i32) -> TicketPolicyInput {
    TicketPolicyInput {
        pays,
        includes_family: family.is_some(),
        max_family_members: family.unwrap_or(0),
        expected_version: version,
    }
}

fn cost(amount: i64, version: i32) -> TicketCostInput {
    TicketCostInput {
        amount: Some(Money::from_halalas(amount)),
        expected_version: version,
    }
}

async fn get(w: &World) -> TicketPolicy {
    ticket_policy::get(&w.module, &caller(&w.hr)).await.unwrap()
}

async fn set(w: &World, input: &TicketPolicyInput) -> Result<TicketPolicy, AppError> {
    ticket_policy::set(&w.module, &caller(&w.hr), &meta(), input).await
}

async fn set_cost(
    w: &World,
    nationality: &str,
    input: &TicketCostInput,
) -> Result<TicketPolicy, AppError> {
    ticket_policy::set_cost(&w.module, &caller(&w.hr), &meta(), nationality, input).await
}

fn row(nationality: &str, employee_count: i64, amount: Option<i64>) -> TicketCost {
    TicketCost {
        nationality: nationality.into(),
        employee_count,
        amount: amount.map(Money::from_halalas),
    }
}

/// E2 is Egyptian, E3 Indian; E1 stays Saudi.
async fn of_three_countries(w: &World) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    for (who, nationality) in [(w.people[1], "EGY"), (w.people[2], "IND")] {
        sqlx::query("UPDATE employees SET nationality = $3 WHERE tenant_id = $1 AND id = $2")
            .bind(w.tenant.tenant_id.as_uuid())
            .bind(who)
            .bind(nationality)
            .execute(&mut *tx)
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn a_company_saves_its_policy_and_reads_it_again() {
    let w = world().await;
    let empty = get(&w).await;
    let expected = TicketPolicy {
        version: 0,
        pays: None,
        includes_family: false,
        max_family_members: 0,
        costs: vec![row("SAU", 3, None)],
        may_change: true,
    };
    assert_eq!(empty, expected);

    let saved = set(&w, &policy(TicketPayment::Yearly, Some(10), 0))
        .await
        .unwrap();
    let expected = TicketPolicy {
        version: 1,
        pays: Some(TicketPayment::Yearly),
        includes_family: true,
        max_family_members: 10,
        ..expected
    };
    assert_eq!(saved, expected);
    assert_eq!(get(&w).await, saved);
    // The same again changes nothing.
    let same = set(&w, &policy(TicketPayment::Yearly, Some(10), 1)).await;
    assert_eq!(same.unwrap().version, 1);

    for members in [0, -1, 11] {
        refused(
            set(&w, &policy(TicketPayment::Yearly, Some(members), 1)).await,
            ErrorCode::ValidationFailed,
            "max_family_members",
            "OUT_OF_RANGE",
        );
    }
    // Family off stores 0 members, whatever number is sent with it.
    let off = TicketPolicyInput {
        max_family_members: 7,
        ..policy(TicketPayment::ByContract, None, 1)
    };
    let saved = set(&w, &off).await.unwrap();
    assert_eq!(
        (
            saved.version,
            saved.pays,
            saved.includes_family,
            saved.max_family_members
        ),
        (2, Some(TicketPayment::ByContract), false, 0)
    );
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_cost_is_kept_per_nationality_and_an_empty_one_is_not_zero() {
    let w = world().await;
    of_three_countries(&w).await;
    // Before the policy itself: the time of payment stays open.
    let saved = set_cost(&w, "EGY", &cost(90_000, 0)).await.unwrap();
    assert_eq!((saved.version, saved.pays), (1, None));
    let zero = set_cost(&w, "SAU", &cost(0, 1)).await.unwrap();
    assert_eq!(
        zero.costs,
        [
            row("EGY", 1, Some(90_000)),
            row("IND", 1, None),
            row("SAU", 1, Some(0))
        ]
    );
    assert_eq!(get(&w).await, zero);
    // The policy leaves the costs alone, and a cost leaves the policy alone.
    let both = set(&w, &policy(TicketPayment::Yearly, Some(2), 2))
        .await
        .unwrap();
    assert_eq!(both.costs, zero.costs);
    let higher = set_cost(&w, "EGY", &cost(95_000, 3)).await.unwrap();
    assert_eq!((higher.version, higher.max_family_members), (4, 2));
    assert_eq!(higher.costs[0], row("EGY", 1, Some(95_000)));
    let same = set_cost(&w, "EGY", &cost(95_000, 4)).await.unwrap();
    assert_eq!(same.version, 4);

    for amount in [-1, 1_000_000_001] {
        refused(
            set_cost(&w, "IND", &cost(amount, 4)).await,
            ErrorCode::ValidationFailed,
            "amount",
            "OUT_OF_RANGE",
        );
    }
    for code in ["XXX", "egy", ""] {
        let answer = set_cost(&w, code, &cost(1, 4)).await;
        assert_eq!(answer.unwrap_err().code, ErrorCode::NotFound, "{code}");
    }

    // Who left is not counted; a nationality with a cost stays, one without goes.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "UPDATE employees SET status = 'INACTIVE', end_date = DATE '2027-01-31' \
         WHERE tenant_id = $1 AND nationality IN ('EGY', 'IND')",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        get(&w).await.costs,
        [row("SAU", 1, Some(0)), row("EGY", 0, Some(95_000))]
    );
    w.db.drop_database().await;
}

/// T-0290 (0192): emptied, there is no cost, and the audit keeps what it was; another company's cost stays.
#[tokio::test]
async fn a_cost_is_emptied_again() {
    let w = world().await;
    let (migrator, user) = (w.db.migrator(), w.db.app_user());
    let other = access::testing::tenant_with_roles(migrator, user, &group_world::REGISTRY).await;
    let stranger =
        access::testing::member_with_role(migrator, user, other, DefaultRole::Owner).await;
    let stranger: Caller<'_> = caller(&stranger);
    let theirs = ticket_policy::set_cost(&w.module, &stranger, &meta(), "SAU", &cost(7, 0)).await;
    let theirs = theirs.unwrap();
    set_cost(&w, "SAU", &cost(90_000, 0)).await.unwrap();

    let empty = |expected_version| TicketCostInput {
        amount: None,
        expected_version,
    };
    let now = set_cost(&w, "SAU", &empty(1)).await.unwrap();
    assert_eq!((now.version, &now.costs), (2, &vec![row("SAU", 3, None)]));
    // Empty already: nothing changes.
    assert_eq!(set_cost(&w, "SAU", &empty(2)).await.unwrap(), now);
    assert_eq!(
        ticket_policy::get(&w.module, &stranger).await.unwrap(),
        theirs
    );

    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let rows: Vec<(serde_json::Value, serde_json::Value)> = sqlx::query_as(
        "SELECT before_data, after_data FROM audit_events \
         WHERE action = 'payroll.ticket_policy.update_cost' ORDER BY occurred_at",
    )
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    drop(tx);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[1].0["amount"], 90_000);
    assert_eq!(rows[1].1["nationality"], "SAU");
    assert!(rows[1].1["amount"].is_null());

    // Without the field it is a mistake, not an emptying.
    let sent = serde_json::json!({ "expected_version": 2 });
    assert!(serde_json::from_value::<TicketCostInput>(sent).is_err());
    let sent = serde_json::json!({ "amount": null, "expected_version": 2 });
    let read: TicketCostInput = serde_json::from_value(sent).unwrap();
    assert_eq!(read, empty(2));
    w.db.drop_database().await;
}

#[tokio::test]
async fn two_people_who_save_follow_each_other() {
    let w = world().await;
    let stale = |answer| {
        refused(
            answer,
            ErrorCode::Conflict,
            "expected_version",
            "STALE_VERSION",
        );
    };
    // The very first save, twice at the same moment: one of them wins.
    let (yearly, contract) = (
        policy(TicketPayment::Yearly, None, 0),
        policy(TicketPayment::ByContract, None, 0),
    );
    let (one, two) = tokio::join!(set(&w, &yearly), set(&w, &contract));
    let (won, lost) = if one.is_ok() { (one, two) } else { (two, one) };
    let won = won.unwrap();
    stale(lost);
    assert_eq!(get(&w).await, won);

    // Policy and costs have one version.
    set_cost(&w, "SAU", &cost(5, 1)).await.unwrap();
    stale(set(&w, &policy(TicketPayment::Yearly, Some(3), 1)).await);
    stale(set_cost(&w, "SAU", &cost(6, 1)).await);
    assert_eq!(get(&w).await.costs, [row("SAU", 3, Some(5))]);
    w.db.drop_database().await;
}

#[tokio::test]
async fn rights_audit_and_another_company() {
    let w = world().await;
    set(&w, &policy(TicketPayment::Yearly, Some(2), 0))
        .await
        .unwrap();
    set_cost(&w, "SAU", &cost(100, 1)).await.unwrap();
    let now = set_cost(&w, "SAU", &cost(200, 2)).await.unwrap();

    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let rows: Vec<(String, serde_json::Value, serde_json::Value)> = sqlx::query_as(
        "SELECT action, before_data, after_data FROM audit_events \
         WHERE action LIKE 'payroll.ticket_policy.%' ORDER BY occurred_at",
    )
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    drop(tx);
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].0, "payroll.ticket_policy.update");
    assert_eq!(rows[0].1["pays"], serde_json::Value::Null);
    assert_eq!(rows[0].2["max_family_members"], 2);
    assert_eq!(rows[2].0, "payroll.ticket_policy.update_cost");
    assert_eq!(rows[2].1["amount"], 100);
    assert_eq!(rows[2].2["amount"], 200);
    assert_eq!(rows[2].2["nationality"], "SAU");

    // (role, reads, changes)
    for (role, reads, changes) in [
        (DefaultRole::Owner, true, true),
        (DefaultRole::HrAdmin, true, true),
        (DefaultRole::HrOfficer, true, false),
        (DefaultRole::Manager, false, false),
        (DefaultRole::Employee, false, false),
    ] {
        let who = member(&w, role).await;
        let who = caller(&who);
        let what = format!("{role:?}");
        let read = ticket_policy::get(&w.module, &who).await;
        if reads {
            assert_eq!(read.unwrap().may_change, changes, "{what}");
        } else {
            forbidden(read, &what);
        }
        // The same values again: nothing differs, so the version stays for the next role.
        let input = policy(TicketPayment::Yearly, Some(2), now.version);
        let save = ticket_policy::set(&w.module, &who, &meta(), &input).await;
        let input = cost(200, now.version);
        let pay = ticket_policy::set_cost(&w.module, &who, &meta(), "SAU", &input).await;
        if changes {
            assert_eq!(save.unwrap().version, now.version, "{what}");
            assert_eq!(pay.unwrap().version, now.version, "{what}");
        } else {
            forbidden(save, &what);
            forbidden(pay, &what);
        }
    }

    // Another company starts with nothing, and what it saves stays its own.
    let (migrator, user) = (w.db.migrator(), w.db.app_user());
    let other = access::testing::tenant_with_roles(migrator, user, &group_world::REGISTRY).await;
    let stranger =
        access::testing::member_with_role(migrator, user, other, DefaultRole::Owner).await;
    let stranger: Caller<'_> = caller(&stranger);
    let theirs = ticket_policy::get(&w.module, &stranger).await.unwrap();
    assert_eq!((theirs.version, theirs.pays), (0, None));
    assert!(theirs.costs.is_empty());
    let input = cost(7, 0);
    let theirs = ticket_policy::set_cost(&w.module, &stranger, &meta(), "SAU", &input)
        .await
        .unwrap();
    assert_eq!(theirs.costs, [row("SAU", 0, Some(7))]);
    assert_eq!(get(&w).await, now);
    w.db.drop_database().await;
}

#[tokio::test]
async fn the_database_refuses_what_the_api_never_sends() {
    let w = world().await;
    for (statement, why) in [
        (
            "INSERT INTO payroll_ticket_policies (tenant_id, includes_family, max_family_members) VALUES ($1, false, 1)",
            "members without family",
        ),
        (
            "INSERT INTO payroll_ticket_policies (tenant_id, includes_family, max_family_members) VALUES ($1, true, 0)",
            "family without members",
        ),
        (
            "INSERT INTO payroll_ticket_policies (tenant_id, includes_family, max_family_members) VALUES ($1, true, 11)",
            "too many members",
        ),
        (
            "INSERT INTO payroll_ticket_policies (tenant_id, pays) VALUES ($1, 'MONTHLY')",
            "an unknown time",
        ),
        (
            "INSERT INTO payroll_ticket_costs (tenant_id, nationality, amount) VALUES ($1, 'EGY', -1)",
            "a cost below zero",
        ),
        (
            "INSERT INTO payroll_ticket_costs (tenant_id, nationality, amount) VALUES ($1, 'eg', 1)",
            "no code of a country",
        ),
    ] {
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        let answer = sqlx::query(statement)
            .bind(w.tenant.tenant_id.as_uuid())
            .execute(&mut *tx)
            .await;
        let error = answer.expect_err(why);
        let code = error.as_database_error().and_then(|e| e.code());
        assert_eq!(code.as_deref(), Some("23514"), "{why}");
    }
    w.db.drop_database().await;
}
