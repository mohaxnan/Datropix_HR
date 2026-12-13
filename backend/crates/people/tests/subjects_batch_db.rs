//! T-0156: `subjects_of` (one batched read, used by attendance) against `subject_of_employee` (one
//! employee at a time) on a real PostgreSQL (TestDb). Synthetic data only.
//!
//! An org tree four levels deep plus a second root, employees with and without a unit, with and
//! without a user, and manager chains in which some managers have no user (the chain must stop
//! there) — the batched subjects must equal the per-employee ones exactly (order included).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use access::testing::{member, tenant_with_roles};
use access::{DataScope, Registry};
use db::testing::TestDb;
use uuid::Uuid;

const REGISTRY: Registry = Registry::new(&[access::PERMISSIONS, people::PERMISSIONS]);

const EMPLOYEES: usize = 36;

#[tokio::test]
async fn batched_subjects_equal_the_per_employee_subject() {
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let t = *tenant.tenant_id.as_uuid();
    let mut members = Vec::new();
    for _ in 0..12 {
        members.push(
            member(
                db.migrator(),
                db.app_user(),
                tenant,
                &[("employee", DataScope::OwnSelf)],
            )
            .await,
        );
    }
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', 'Synthetic') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    // root → a → b → c, and a second root.
    let mut units: Vec<Uuid> = Vec::new();
    for (index, parent) in [None, Some(0usize), Some(1), Some(2), None]
        .into_iter()
        .enumerate()
    {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO org_units (tenant_id, name_ar, name_en, parent_id) VALUES ($1, $2, $2, $3) RETURNING id",
        )
        .bind(t)
        .bind(format!("Unit {index}"))
        .bind(parent.map(|p| units[p]))
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        units.push(id);
    }
    let mut ids: Vec<Uuid> = Vec::new();
    for i in 0..EMPLOYEES {
        let unit = (i % 6 != 5).then(|| units[i % units.len()]);
        // Employee i reports to an earlier employee (a chain several levels deep).
        let manager = (i > 0).then(|| ids[(i * 7 + 3) % i]);
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
             family_name_en, nationality, gender, hire_date, legal_entity_id, org_unit_id, manager_id) \
             VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', DATE '2020-01-01', $3, $4, $5) \
             RETURNING id",
        )
        .bind(t)
        .bind(format!("S{i:03}"))
        .bind(entity)
        .bind(unit)
        .bind(manager)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        ids.push(id);
    }
    // Users for every third employee only: chains break at managers without a user.
    for (k, membership) in members.iter().enumerate() {
        people::directory::seed_user_link(&mut tx, ids[k * 3], membership.membership_id)
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();

    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let mut asked = ids.clone();
    asked.push(Uuid::now_v7()); // unknown: missing from the map
    asked.push(ids[4]); // a duplicate changes nothing
    let batched = people::directory::subjects_of(&mut tx, &asked)
        .await
        .unwrap();
    assert_eq!(batched.len(), EMPLOYEES);
    let (mut deep_units, mut managers_seen, mut broken_chain) = (0, 0, 0);
    for (index, id) in ids.iter().enumerate() {
        let single = people::directory::subject_of_employee(&mut tx, *id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(batched.get(id), Some(&single), "employee {index}");
        if single.org_units.len() >= 3 {
            deep_units += 1;
        }
        if !single.managers.is_empty() {
            managers_seen += 1;
        }
        if index > 0 && single.managers.is_empty() {
            broken_chain += 1;
        }
    }
    // The data really exercises deep unit chains, manager chains and chains cut at a user-less
    // manager.
    assert!(deep_units > 0 && managers_seen > 0 && broken_chain > 0);
    assert!(
        people::directory::subjects_of(&mut tx, &[])
            .await
            .unwrap()
            .is_empty()
    );
    tx.commit().await.unwrap();
}
