//! B. SQL layer, run as `app_user` AND `app_worker` (real logins, real RLS) on EVERY registered
//! tenant table: I-SQL-1 read, I-SQL-2 insert, I-SQL-3 update/delete, I-SQL-4 move, I-SQL-5 fail
//! closed, I-SQL-7 FK existence oracle, I-SQL-9 error side channel, I-SQL-11 pg_stats.
//! Tenant A attacks tenant B; ground truth is read through a superuser pool (RLS bypassed).
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

use isolation_tests::fixture::{Tenant, World};
use isolation_tests::probe::{self, DbFailure, count, failure, foreign_rows};
use isolation_tests::registry::{
    FK_PROBES, FkTarget, RUNTIME_ROLES, TENANT_TABLES, USERS_FK_TRACKING_CARD,
};
use kernel::{RequestContext, RequestId};
use sqlx::{AssertSqlSafe, PgPool};
use uuid::Uuid;

/// I-SQL-9 on every captured error: no value of tenant B may appear in what A reads back.
fn assert_no_leak(b: &Tenant, failure: &DbFailure, what: &str) {
    let text = failure.text();
    for secret in [b.marker.as_str(), b.tag.as_str(), b.only_role_code.as_str()] {
        assert!(
            !text.contains(secret),
            "I-SQL-9: {what}: the error shows tenant B's value `{secret}`: {text}"
        );
    }
}

async fn pools(world: &World) -> Vec<(&'static str, PgPool)> {
    let mut pools = Vec::new();
    for role in RUNTIME_ROLES {
        pools.push((role, world.db.raw_pool_as(role).await));
    }
    pools
}

async fn close(pools: Vec<(&'static str, PgPool)>) {
    for (_, pool) in pools {
        pool.close().await;
    }
}

#[tokio::test]
async fn sql1_a_reads_exactly_its_own_rows_and_never_a_b_row() {
    let world = World::create().await;
    let (a, b) = (&world.a, &world.b);
    let pools = pools(&world).await;
    for (role, pool) in &pools {
        for table in TENANT_TABLES {
            let name = table.name;
            let b_id = world.some_id(name, b.id).await;
            let mut tx = probe::begin(pool, Some(&a.id.to_string())).await;
            let seen = count(&mut tx, name).await.unwrap();
            assert_eq!(
                seen,
                world.owned_rows(name, a.id).await,
                "{role} {name}: A sees a different number of rows than A owns"
            );
            assert_eq!(
                foreign_rows(&mut tx, name, a.id).await.unwrap(),
                0,
                "{role} {name}"
            );
            // Audited: registry table name.
            let by_id: i64 = sqlx::query_scalar(AssertSqlSafe(format!(
                "SELECT count(*) FROM {name} WHERE id = $1 OR tenant_id = $2"
            )))
            .bind(b_id)
            .bind(b.id)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(
                by_id, 0,
                "{role} {name}: a known B id / B tenant filter returned rows"
            );
            tx.rollback().await.unwrap();

            // The empty tenant C sees nothing at all.
            let mut tx = probe::begin(pool, Some(&world.c.to_string())).await;
            assert_eq!(count(&mut tx, name).await.unwrap(), 0, "{role} {name} as C");
            tx.rollback().await.unwrap();
        }
    }
    close(pools).await;
    world.drop().await;
}

#[tokio::test]
async fn sql2_insert_with_tenant_b_fails_42501_and_writes_nothing_positive_control_succeeds() {
    let world = World::create().await;
    let (a, b) = (&world.a, &world.b);
    let pools = pools(&world).await;
    for (role, pool) in &pools {
        for table in TENANT_TABLES {
            let name = table.name;
            let before = world.tenant_hash(name, b.id).await;
            let user = world.fresh_user().await;
            let mut tx = probe::begin(pool, Some(&a.id.to_string())).await;
            let error = world
                .insert(&mut tx, table, b.id, user, a.owner_membership, a)
                .await
                .expect_err(&format!("{role} {name}: insert with tenant B must fail"));
            tx.rollback().await.ok();
            let error = failure(&error);
            assert_eq!(error.code, "42501", "{role} {name}: {error:?}");
            assert_no_leak(b, &error, &format!("{role} {name} insert"));
            assert_eq!(
                world.tenant_hash(name, b.id).await,
                before,
                "{role} {name}: B changed"
            );

            // Positive control: the same fixture with A's own tenant works, so the 42501 above is RLS.
            // A table the role may not insert into at all (user_memberships: accept door only, ADR-0002
            // A2.4 rule 1, T-0091) must refuse its own tenant too, with the same 42501.
            let user = world.fresh_user().await;
            let mut tx = probe::begin(pool, Some(&a.id.to_string())).await;
            let can_insert: bool = sqlx::query_scalar(
                "SELECT has_any_column_privilege(current_user, $1::regclass, 'INSERT')",
            )
            .bind(name)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            let written = world
                .insert(&mut tx, table, a.id, user, a.owner_membership, a)
                .await;
            if can_insert {
                let written = written
                    .unwrap_or_else(|e| panic!("{role} {name}: positive control failed: {e}"));
                assert!(
                    written >= 1,
                    "{role} {name}: positive control wrote nothing"
                );
            } else {
                let error = written.expect_err(&format!("{role} {name}: insert without privilege"));
                assert_eq!(failure(&error).code, "42501", "{role} {name}");
            }
            tx.rollback().await.ok();
        }
    }
    close(pools).await;
    world.drop().await;
}

/// The first column `role` may UPDATE in `table`, if any.
async fn updatable_column(world: &World, role: &str, table: &str) -> Option<String> {
    sqlx::query_scalar(
        "SELECT attname::text FROM pg_attribute
         WHERE attrelid = $2::regclass AND attnum > 0 AND NOT attisdropped
           AND has_column_privilege($1, attrelid, attnum, 'UPDATE')
         ORDER BY attnum LIMIT 1",
    )
    .bind(role)
    .bind(table)
    .fetch_optional(&world.admin)
    .await
    .unwrap()
}

/// Tables with a version trigger (an UPDATE must raise `version` by one).
const VERSION_GUARDED: &[&str] = &["public.exit_cases"];

/// Tables whose row trigger refuses every UPDATE that changes nothing (0181: a request is released once, by a cancelled settlement). The row
/// trigger runs only for a row that RLS lets the role reach, so its refusal (23514) is the positive control.
const CHANGE_GUARDED: &[&str] = &["public.eos_settlement_requests"];

#[tokio::test]
async fn sql3_update_and_delete_of_a_b_row_affect_nothing() {
    let world = World::create().await;
    let (a, b) = (&world.a, &world.b);
    let pools = pools(&world).await;
    for (role, pool) in &pools {
        for table in TENANT_TABLES {
            let name = table.name;
            let b_id = world.some_id(name, b.id).await;
            let a_id = world.some_id(name, a.id).await;
            let b_row = world.row_hash(name, b_id).await;
            let column = updatable_column(&world, role, name).await;
            // Tables whose trigger demands `version = version + 1` on every UPDATE (0074): the
            // no-op write must bump it too, or the positive control is refused by that guard.
            let bump = if VERSION_GUARDED.contains(&name) {
                ", version = version + 1"
            } else {
                ""
            };
            let update = match &column {
                // Audited: registry table name + catalog column name + constant text.
                Some(column) => {
                    format!("UPDATE {name} SET {column} = {column}{bump} WHERE id = $1")
                }
                None => format!("UPDATE {name} SET tenant_id = tenant_id WHERE id = $1"),
            };

            let mut tx = probe::begin(pool, Some(&a.id.to_string())).await;
            match sqlx::query(AssertSqlSafe(update.clone()))
                .bind(b_id)
                .execute(&mut *tx)
                .await
            {
                Ok(done) => {
                    assert!(column.is_some());
                    assert_eq!(
                        done.rows_affected(),
                        0,
                        "{role} {name}: UPDATE reached a B row"
                    );
                }
                Err(error) => {
                    // No UPDATE privilege at all: refused before any row is looked at.
                    assert!(column.is_none(), "{role} {name}: {error}");
                    let error = failure(&error);
                    assert_eq!(error.code, "42501", "{role} {name}: {error:?}");
                    assert_no_leak(b, &error, &format!("{role} {name} update"));
                }
            }
            tx.rollback().await.ok();

            // Positive control: the same UPDATE reaches A's own row (so 0 above is RLS, not a typo).
            if column.is_some() {
                let mut tx = probe::begin(pool, Some(&a.id.to_string())).await;
                let done = sqlx::query(AssertSqlSafe(update))
                    .bind(a_id)
                    .execute(&mut *tx)
                    .await;
                if CHANGE_GUARDED.contains(&name) {
                    let error = done.expect_err(&format!("{role} {name}: positive control"));
                    let error = failure(&error);
                    assert_eq!(error.code, "23514", "{role} {name}: {error:?}");
                } else {
                    let done =
                        done.unwrap_or_else(|e| panic!("{role} {name}: positive control: {e}"));
                    assert_eq!(done.rows_affected(), 1, "{role} {name}: positive control");
                }
                tx.rollback().await.unwrap();
            }

            let mut tx = probe::begin(pool, Some(&a.id.to_string())).await;
            // Audited: registry table name.
            let delete = sqlx::query(AssertSqlSafe(format!("DELETE FROM {name} WHERE id = $1")))
                .bind(b_id)
                .execute(&mut *tx)
                .await;
            tx.rollback().await.ok();
            let may_delete: bool =
                sqlx::query_scalar("SELECT has_table_privilege($1, $2::regclass, 'DELETE')")
                    .bind(role)
                    .bind(name)
                    .fetch_one(&world.admin)
                    .await
                    .unwrap();
            match delete {
                Ok(done) => {
                    assert!(may_delete);
                    assert_eq!(
                        done.rows_affected(),
                        0,
                        "{role} {name}: DELETE reached a B row"
                    );
                }
                Err(error) => {
                    assert!(!may_delete, "{role} {name}: {error}");
                    let error = failure(&error);
                    assert_eq!(error.code, "42501", "{role} {name}: {error:?}");
                    assert_no_leak(b, &error, &format!("{role} {name} delete"));
                }
            }
            assert_eq!(
                world.row_hash(name, b_id).await,
                b_row,
                "{role} {name}: B row changed"
            );
        }
    }
    close(pools).await;
    world.drop().await;
}

#[tokio::test]
async fn sql4_moving_an_own_row_to_tenant_b_fails_42501() {
    let world = World::create().await;
    let (a, b) = (&world.a, &world.b);
    let pools = pools(&world).await;
    for (role, pool) in &pools {
        for table in TENANT_TABLES {
            let name = table.name;
            let a_id = world.some_id(name, a.id).await;
            let a_row = world.row_hash(name, a_id).await;
            let mut tx = probe::begin(pool, Some(&a.id.to_string())).await;
            // Audited: registry table name.
            let error = sqlx::query(AssertSqlSafe(format!(
                "UPDATE {name} SET tenant_id = $1 WHERE id = $2"
            )))
            .bind(b.id)
            .bind(a_id)
            .execute(&mut *tx)
            .await
            .expect_err(&format!("{role} {name}: moving a row to B must fail"));
            tx.rollback().await.ok();
            let error = failure(&error);
            assert_eq!(error.code, "42501", "{role} {name}: {error:?}");
            assert_no_leak(b, &error, &format!("{role} {name} move"));
            assert!(a_row.is_some(), "{role} {name}: sanity");
            assert_eq!(world.row_hash(name, a_id).await, a_row, "{role} {name}");
        }
    }
    close(pools).await;
    world.drop().await;
}

#[tokio::test]
async fn sql5_no_empty_unknown_or_garbage_context_fails_closed_and_the_db_layer_refuses() {
    let world = World::create().await;
    let a = &world.a;
    let random = Uuid::now_v7().to_string();
    let contexts: [(&str, Option<&str>); 4] = [
        ("unset", None),
        ("empty", Some("")),
        ("unknown uuid", Some(&random)),
        ("garbage", Some("not-a-uuid")),
    ];
    let pools = pools(&world).await;
    for (role, pool) in &pools {
        for (label, context) in contexts {
            for table in TENANT_TABLES {
                let name = table.name;
                let mut tx = probe::begin(pool, context).await;
                match count(&mut tx, name).await {
                    Ok(seen) => assert_eq!(seen, 0, "{role} {name} context {label}: rows visible"),
                    // A garbage value fails the uuid cast: still closed (an error, no rows).
                    Err(error) => {
                        assert_eq!(failure(&error).code, "22P02", "{role} {name} {label}")
                    }
                }
                tx.rollback().await.ok();

                let user = world.fresh_user().await;
                let mut tx = probe::begin(pool, context).await;
                let written = world
                    .insert(&mut tx, table, a.id, user, a.owner_membership, a)
                    .await;
                tx.rollback().await.ok();
                let error = written.expect_err(&format!(
                    "{role} {name} context {label}: a write succeeded without a valid tenant"
                ));
                // The code, not only an error: NOT NULL or a foreign key would refuse some of these rows even without a policy, and
                // RLS is checked before them. A garbage value fails the cast in the policy, unless the role may not write at all.
                let code = failure(&error).code;
                assert!(
                    code == "42501" || (label == "garbage" && code == "22P02"),
                    "{role} {name} context {label}: refused with {code}, not by the policy"
                );
            }
        }
    }
    close(pools).await;

    // The db layer refuses a tenant transaction for a request without a tenant (typed error).
    let anonymous = RequestContext::anonymous(RequestId::generate());
    for database in [world.db.app_user(), world.db.app_worker()] {
        let refused = database.begin_for_request(&anonymous).await;
        assert!(
            matches!(refused, Err(db::DbError::MissingTenantContext)),
            "begin_for_request without a tenant must be MissingTenantContext"
        );
    }
    world.drop().await;
}

fn probe_value(tenant: &Tenant, target: FkTarget) -> String {
    match target {
        FkTarget::Membership => tenant.owner_membership.to_string(),
        FkTarget::RoleId => tenant.role_ids["owner"].to_string(),
        FkTarget::RoleCode => tenant.only_role_code.clone(),
        FkTarget::LegalEntity => tenant.legal_entity.to_string(),
        FkTarget::Job => tenant.job.to_string(),
        FkTarget::ApprovalRequestType => tenant.approval_request_type.to_string(),
        FkTarget::ApprovalRequest => tenant.approval_request.to_string(),
        FkTarget::OrgUnit => tenant.org_unit.to_string(),
        FkTarget::Position => tenant.position.to_string(),
        FkTarget::Employee => tenant.employee.to_string(),
        FkTarget::LeaveType => tenant.leave_type.to_string(),
        FkTarget::Shift => tenant.shift.to_string(),
        FkTarget::PayrollRun => tenant.payroll_run.to_string(),
        FkTarget::PayrollTransfer => tenant.payroll_transfer.to_string(),
        FkTarget::Loan => tenant.loan.to_string(),
        FkTarget::LoanType => tenant.loan_type.to_string(),
        FkTarget::LetterTemplate => tenant.letter_template.to_string(),
        FkTarget::TodayAlert => tenant.today_alert.to_string(),
        FkTarget::CustodyAsset => tenant.custody_asset.to_string(),
        FkTarget::CustodyType => tenant.custody_type.to_string(),
        FkTarget::CustodyUndertaking => tenant.custody_undertaking.to_string(),
        FkTarget::CustodyRequest => tenant.custody_request.to_string(),
        FkTarget::CustodyAssignment => tenant.custody_assignment.to_string(),
        FkTarget::Violation => tenant.violation.to_string(),
        FkTarget::TaskTemplate => tenant.task_template.to_string(),
        FkTarget::CompanyTask => tenant.company_task.to_string(),
        FkTarget::TaskRule => tenant.task_rule.to_string(),
        FkTarget::TaskSeries => tenant.task_series.to_string(),
        FkTarget::TaskRuleRun => tenant.task_rule_run.to_string(),
        FkTarget::Task => tenant.task.to_string(),
        FkTarget::LoanChangeRequest => tenant.loan_change_request.to_string(),
        FkTarget::LoanPayment => tenant.loan_payment.to_string(),
        FkTarget::LoanSkippedMonth => tenant.loan_skipped_month.to_string(),
        FkTarget::File => tenant.file.to_string(),
        FkTarget::TimeSheet => tenant.time_sheet.to_string(),
        FkTarget::TimeSheetVersion => tenant.time_sheet_version.to_string(),
        FkTarget::TimeSheetDifference => tenant.time_sheet_difference.to_string(),
        FkTarget::WorkLocation => tenant.work_location.to_string(),
        FkTarget::EmploymentChange => tenant.employment_change.to_string(),
        FkTarget::TimePolicy => tenant.time_policy.to_string(),
        FkTarget::EmployeeGroup => tenant.employee_group.to_string(),
        FkTarget::CustomField => tenant.custom_field.to_string(),
        FkTarget::TimePunch => tenant.time_punch.to_string(),
        FkTarget::PunchLocationGroup => tenant.punch_location_group.to_string(),
        FkTarget::ExitCase => tenant.exit_case.to_string(),
        FkTarget::EosRules => tenant.eos_rules.to_string(),
        FkTarget::EosSettlement => tenant.eos_settlement.to_string(),
        FkTarget::EosSettlementEntry => tenant.eos_settlement_entry.to_string(),
        FkTarget::EosSettlementPayment => tenant.eos_settlement_payment.to_string(),
        FkTarget::EosSettlementPaymentReversal => {
            tenant.eos_settlement_payment_reversal.to_string()
        }
        FkTarget::Objection => tenant.objection.to_string(),
        FkTarget::TimeDevice => tenant.time_device.to_string(),
        FkTarget::LeaveEntitlement => tenant.leave_entitlement.to_string(),
        FkTarget::LeaveRequest => tenant.leave_request.to_string(),
        FkTarget::BusinessUnit => tenant.business_unit.to_string(),
        FkTarget::Grade => tenant.grade.to_string(),
        FkTarget::Area => tenant.area.to_string(),
        FkTarget::EmployeeDraft => tenant.employee_draft.to_string(),
        FkTarget::PrehireSpace => tenant.prehire_space.to_string(),
        FkTarget::Notification => tenant.notification.to_string(),
        FkTarget::EmailOutbox => tenant.email_outbox.to_string(),
        FkTarget::Contract => tenant.contract.to_string(),
        FkTarget::ContractPayChange => tenant.contract_pay_change.to_string(),
        FkTarget::EmploymentEvent => tenant.employment_event.to_string(),
        FkTarget::SalaryHold => tenant.salary_hold.to_string(),
        FkTarget::AsyncOperation => tenant.async_operation.to_string(),
        FkTarget::PayGroup => tenant.pay_group.to_string(),
        FkTarget::TripPolicy => tenant.trip_policy.to_string(),
        FkTarget::HourPolicy => tenant.hour_policy.to_string(),
        FkTarget::TripCity => tenant.trip_city.to_string(),
        FkTarget::Trip => tenant.trip.to_string(),
        FkTarget::ApprovalChain => tenant.approval_chain.to_string(),
        FkTarget::LetterKindCode => tenant.letter_kind_code.clone(),
        FkTarget::LetterTemplateVersion => tenant.letter_template_version.to_string(),
        FkTarget::LetterNumberSeries => tenant.letter_number_series.to_string(),
    }
}

fn random_value(target: FkTarget) -> String {
    match target {
        FkTarget::RoleCode => format!("zzr{}", &Uuid::now_v7().simple().to_string()[20..]),
        FkTarget::LetterKindCode => {
            format!("co_zz{}", &Uuid::now_v7().simple().to_string()[20..])
        }
        _ => Uuid::now_v7().to_string(),
    }
}

#[tokio::test]
async fn sql7_a_real_b_parent_and_a_random_id_give_the_same_fk_error() {
    let world = World::create().await;
    let (a, b) = (&world.a, &world.b);
    let pools = pools(&world).await;
    let mut answered_by_another = Vec::new();
    for (role, pool) in &pools {
        for fk in FK_PROBES {
            let real = probe_value(b, fk.target);
            let random = random_value(fk.target);
            let mut errors = Vec::new();
            for value in [&real, &random] {
                let mut tx = probe::begin(pool, Some(&a.id.to_string())).await;
                let error = sqlx::query(fk.statement)
                    .bind(value)
                    .bind(a.id)
                    .bind(a.bare_membership)
                    .execute(&mut *tx)
                    .await
                    .expect_err(&format!(
                        "{role} {}: child pointing at {value} accepted",
                        fk.constraint
                    ));
                tx.rollback().await.ok();
                errors.push(failure(&error));
            }
            let (with_real, with_random) = (&errors[0], &errors[1]);
            // A role that may not write the child's own column is refused before the FK is looked at, for both values.
            // Asked per column: a role may be granted another column of the table only.
            let (table, constraint) = fk.constraint.rsplit_once('.').expect("schema.table.fk");
            let writes: bool = sqlx::query_scalar(
                "SELECT bool_or(has_column_privilege($1, c.conrelid, a.attnum, 'INSERT, UPDATE'))
                 FROM pg_constraint c
                 JOIN pg_attribute a ON a.attrelid = c.conrelid AND a.attnum = ANY (c.conkey)
                 WHERE c.conrelid = $2::regclass AND c.conname = $3 AND a.attname <> 'tenant_id'",
            )
            .bind(*role)
            .bind(table)
            .bind(constraint)
            .fetch_one(&world.admin)
            .await
            .unwrap();
            let expected = if writes { "23503" } else { "42501" };
            assert_eq!(
                with_real.code, expected,
                "{role} {}: {with_real:?}",
                fk.constraint
            );
            if writes {
                // The key under test refused it, not another one of the same statement. A key over more columns may be answered by
                // one over a part of them: no row of B can be named in it without naming that parent too.
                let answered = with_real.constraint.as_deref().unwrap_or("none");
                let part: bool = sqlx::query_scalar(
                    "SELECT EXISTS (SELECT 1 FROM pg_constraint c JOIN pg_constraint o ON o.conrelid = c.conrelid \
                     WHERE c.conrelid = $1::regclass AND c.conname = $2 AND o.conname = $3 AND o.contype = 'f' \
                       AND o.conkey <@ c.conkey)",
                )
                .bind(table)
                .bind(constraint)
                .bind(answered)
                .fetch_one(&world.admin)
                .await
                .unwrap();
                if !part {
                    answered_by_another.push(format!("{role} {}: {answered}", fk.constraint));
                }
            }
            assert_eq!(
                with_real.masked(&[&real]),
                with_random.masked(&[&random]),
                "{role} {}: the error differs for a real B value and a random one (existence oracle)",
                fk.constraint
            );
            assert_no_leak(b, &with_real.masked(&[&real]), fk.constraint);
        }
    }
    close(pools).await;
    world.drop().await;
    assert!(
        answered_by_another.is_empty(),
        "another constraint answered than the key under test: {answered_by_another:#?}"
    );
}

/// I-SQL-7 for `user_memberships.user_id` (a single FK to the GLOBAL `users` table). It was an
/// existence oracle + "add B's user to A by id" while runtime roles could INSERT memberships; since
/// T-0091 (migration 0011, ADR-0002 A2.4 rule 1, {USERS_FK_TRACKING_CARD} invite/accept path) only the
/// accept door creates memberships, so a real and a random user id get the SAME refusal (42501,
/// privilege) for every runtime role — nothing to tell apart, nothing written.
#[tokio::test]
async fn sql7_users_fk_is_no_existence_oracle_runtime_cannot_insert_memberships() {
    let world = World::create().await;
    let (a, b) = (&world.a, &world.b);
    let insert = "INSERT INTO user_memberships (tenant_id, user_id) VALUES ($1, $2)";
    for role in RUNTIME_ROLES {
        let pool = world.db.raw_pool_as(role).await;
        let mut outcomes = Vec::new();
        for user in [b.only_user, Uuid::now_v7()] {
            let mut tx = probe::begin(&pool, Some(&a.id.to_string())).await;
            let error = sqlx::query(insert)
                .bind(a.id)
                .bind(user)
                .execute(&mut *tx)
                .await
                .expect_err(&format!(
                    "{role}: a membership insert succeeded ({USERS_FK_TRACKING_CARD})"
                ));
            tx.rollback().await.ok();
            let error = failure(&error);
            assert_eq!(error.code, "42501", "{role}: {error:?}");
            assert_no_leak(b, &error, &format!("{role} user_memberships insert"));
            outcomes.push((error.code.clone(), error.message.clone()));
        }
        assert_eq!(
            outcomes[0], outcomes[1],
            "{role}: real and random user id must fail alike"
        );
        pool.close().await;
    }
    world.drop().await;
}

/// I-SQL-9 / A1.5 positive side: B's unique values (role code, setting key, flag key) are free in A,
/// so a duplicate error can never tell A that B uses a value.
#[tokio::test]
async fn sql9_b_unique_values_are_free_in_a_no_duplicate_error_oracle() {
    let world = World::create().await;
    let (a, b) = (&world.a, &world.b);
    let b_keys: Vec<(String, String)> = sqlx::query_as(
        "SELECT 'roles', code FROM roles WHERE tenant_id = $1
         UNION ALL SELECT 'tenant_settings', key FROM tenant_settings WHERE tenant_id = $1
         UNION ALL SELECT 'feature_flags', key FROM feature_flags WHERE tenant_id = $1",
    )
    .bind(b.id)
    .fetch_all(&world.admin)
    .await
    .unwrap();
    assert!(b_keys.len() >= 3);
    let pool = world.db.raw_pool_as("app_user").await;
    for (table, key) in b_keys {
        let statement = match table.as_str() {
            "roles" => {
                "INSERT INTO roles (tenant_id, code, name_ar, name_en) VALUES ($1, $2, 'دور', 'x')"
            }
            "tenant_settings" => {
                "INSERT INTO tenant_settings (tenant_id, key, value_type, value) VALUES ($1, $2, 'boolean', 'true')"
            }
            _ => "INSERT INTO feature_flags (tenant_id, key, enabled) VALUES ($1, $2, true)",
        };
        let mut tx = probe::begin(&pool, Some(&a.id.to_string())).await;
        let result = sqlx::query(statement)
            .bind(a.id)
            .bind(&key)
            .execute(&mut *tx)
            .await;
        tx.rollback().await.ok();
        if let Err(error) = result {
            let error = failure(&error);
            // A's own default role codes do collide inside A (A has them too) — that is A's data.
            let a_has_it: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM roles WHERE tenant_id = $1 AND code = $2)",
            )
            .bind(a.id)
            .bind(&key)
            .fetch_one(&world.admin)
            .await
            .unwrap();
            assert!(
                a_has_it && error.code == "23505",
                "{table} `{key}`: B's value is not free in A: {error:?}"
            );
            assert_no_leak(b, &error, &format!("{table} duplicate"));
        }
    }
    pool.close().await;
    world.drop().await;
}

/// Canary for this file's own assertions: with a `USING (true) WITH CHECK (true)` policy on one
/// table, the read probe (I-SQL-1) sees B rows and the insert probe (I-SQL-2) succeeds — i.e. the
/// assertions above would go red. (Full I-MUT-1 matrix: part 2.)
#[tokio::test]
async fn canary_the_read_and_insert_probes_see_a_broken_policy() {
    let world = World::create().await;
    let (a, b) = (&world.a, &world.b);
    sqlx::raw_sql(
        "DROP POLICY tenant_isolation ON legal_entities;
         CREATE POLICY tenant_isolation ON legal_entities USING (true) WITH CHECK (true);",
    )
    .execute(world.db.migrator())
    .await
    .unwrap();
    let table = TENANT_TABLES
        .iter()
        .find(|t| t.name == "public.legal_entities")
        .unwrap();
    let pool = world.db.raw_pool_as("app_user").await;
    let mut tx = probe::begin(&pool, Some(&a.id.to_string())).await;
    assert!(
        foreign_rows(&mut tx, table.name, a.id).await.unwrap() > 0,
        "read probe is blind"
    );
    let user = world.fresh_user().await;
    let written = world
        .insert(&mut tx, table, b.id, user, a.owner_membership, a)
        .await;
    assert!(written.is_ok(), "insert probe is blind: {written:?}");
    tx.rollback().await.unwrap();
    pool.close().await;
    world.drop().await;
}

#[tokio::test]
async fn sql11_pg_stats_shows_nothing_of_tenant_tables_to_the_runtime_roles() {
    let world = World::create().await;
    sqlx::raw_sql("ANALYZE")
        .execute(&world.admin)
        .await
        .unwrap();
    let tables: Vec<String> = TENANT_TABLES.iter().map(|t| t.name.to_owned()).collect();
    let stats_query =
        "SELECT count(*) FROM pg_stats WHERE format('%I.%I', schemaname, tablename) = ANY ($1)";
    let as_admin: i64 = sqlx::query_scalar(stats_query)
        .bind(&tables)
        .fetch_one(&world.admin)
        .await
        .unwrap();
    assert!(
        as_admin > 0,
        "sanity: ANALYZE produced statistics for the tenant tables"
    );
    for role in RUNTIME_ROLES {
        let pool = world.db.raw_pool_as(role).await;
        for context in [None, Some(world.a.id.to_string())] {
            let mut tx = probe::begin(&pool, context.as_deref()).await;
            let visible: i64 = sqlx::query_scalar(stats_query)
                .bind(&tables)
                .fetch_one(&mut *tx)
                .await
                .unwrap();
            assert_eq!(
                visible, 0,
                "{role}: pg_stats exposes column statistics of tenant tables"
            );
            let ext: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM pg_stats_ext WHERE format('%I.%I', schemaname, tablename) = ANY ($1)",
            )
            .bind(&tables)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(ext, 0, "{role}: pg_stats_ext exposes tenant tables");
            tx.rollback().await.ok();
        }
        pool.close().await;
    }
    world.drop().await;
}
