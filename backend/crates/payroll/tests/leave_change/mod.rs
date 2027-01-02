//! T-0153 with the real pay runs: the job that applies an approved change of a leave, as the worker, against a run that is being
//! processed, held or locked (q1176-4). Synthetic data only.

use leave::requests::LeaveStatus;

use super::*;

/// The approved leave of `employee` that stands.
async fn end_of(w: &World, employee: Uuid, start: NaiveDate) -> NaiveDate {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let end = sqlx::query_scalar(
        "SELECT end_date FROM leave_requests WHERE tenant_id = $1 AND employee_id = $2 AND start_date = $3 \
         AND status = 'APPROVED'",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(employee)
    .bind(start)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    end
}

/// A request of HR: the leave that starts on `start` ends with that day. (change, approval request)
pub(super) async fn shortened_to_one_day(
    w: &World,
    employee: Uuid,
    start: NaiveDate,
) -> (Uuid, Uuid) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let sent = sqlx::query_as(
        "WITH t AS (INSERT INTO approval_request_types (tenant_id, code, name_ar, name_en) \
                    VALUES ($1, 'synthetic_change', 'نوع', 'type') RETURNING tenant_id, id), \
              a AS (INSERT INTO approval_requests (tenant_id, request_type_id, requester_membership_id, subject_ref, \
                    chain_id, chain_version, steps, current_step, assignee_role_code) \
                    SELECT tenant_id, id, $3, $2, gen_random_uuid(), 1, '[]', 1, 'owner' FROM t RETURNING id) \
         INSERT INTO leave_changes (tenant_id, leave_request_id, employee_id, kind, end_date_before, end_date_after, \
           return_date, days_change_x100, reason, approval_request_id, requested_by_membership_id) \
         SELECT r.tenant_id, r.id, r.employee_id, 'EARLY_RETURN', r.end_date, $4, $4 + 1, ($4 - r.end_date) * 100, \
           'Synthetic reason', a.id, $3 \
         FROM leave_requests r, a WHERE r.tenant_id = $1 AND r.employee_id = $2 AND r.start_date = $4 \
           AND r.status = 'APPROVED' RETURNING id, approval_request_id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(employee)
    .bind(w.hr.membership_id)
    .bind(start)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    sent
}

/// Nobody has a final settlement (the real ones are tested in eos).
struct NoSettlements;

impl leave::cancel::Settlements for NoSettlements {
    fn sent_to<'a>(
        &'a self,
        _: &'a mut db::TenantTx,
        _: Uuid,
        _: bool,
    ) -> leave::cancel::SettledFuture<'a> {
        Box::pin(async { Ok(None) })
    }
}

/// The job in the worker's transaction `tx`, with the real runs.
pub(super) async fn apply_in(
    w: &World,
    tx: &mut db::TenantTx,
    (change, approval): (Uuid, Uuid),
) -> Result<Option<LeaveStatus>, AppError> {
    let module = leave::Leave::new(w.db.app_worker().clone(), w.clock.clone())
        .with_pay_runs(Arc::new(LockedMonths))
        .with_settlements(Arc::new(NoSettlements));
    leave::change_decision::apply_in(&module, tx, approval, change, LeaveStatus::Approved).await
}

/// The same in a transaction of its own, kept when it worked.
pub(super) async fn apply(w: &World, sent: (Uuid, Uuid)) -> Result<Option<LeaveStatus>, AppError> {
    let mut tx = w.db.app_worker().begin_tenant(&w.tenant).await.unwrap();
    let applied = apply_in(w, &mut tx, sent).await?;
    tx.commit().await.unwrap();
    Ok(applied)
}

async fn status_of(w: &World, change: Uuid) -> String {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let status = sqlx::query_scalar("SELECT status FROM leave_changes WHERE id = $1")
        .bind(change)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    status
}

/// Thirty sick days at full pay came before, so each of the three days of November is paid at 75 %.
async fn sick_in_november(w: &World) {
    let may = |day| NaiveDate::from_ymd_opt(2026, 5, day).unwrap();
    source(w, "LIVE").await;
    approved_leave(w, w.refused, "sick", may(1), may(30)).await;
    approved_leave(w, w.refused, "sick", nov(22), nov(24)).await;
}

/// Somebody works on the run: nothing is written, whatever the type of the leave, and the next attempt applies the change once.
#[tokio::test]
async fn a_change_waits_while_its_run_is_being_processed() {
    for code in ["sick", "unpaid"] {
        let w = world().await;
        source(&w, "LIVE").await;
        approved_leave(&w, w.refused, code, nov(22), nov(24)).await;
        let run = run_of(&w, MONTH).await;
        let sent = shortened_to_one_day(&w, w.refused, nov(22)).await;

        let mut working = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        sqlx::query("SELECT id FROM payroll_runs WHERE id = $1 FOR UPDATE")
            .bind(run)
            .execute(&mut *working)
            .await
            .unwrap();
        let busy = apply(&w, sent).await.unwrap_err();
        assert_eq!(refusal(&busy), [("month", "PAYROLL_BUSY")], "{code}");
        assert_eq!(status_of(&w, sent.0).await, "PENDING", "{code}");
        assert_eq!(end_of(&w, w.refused, nov(22)).await, nov(24), "{code}");
        working.rollback().await.unwrap();

        for done in [Some(LeaveStatus::Approved), None] {
            assert_eq!(apply(&w, sent).await.unwrap(), done, "{code}: once");
        }
        assert_eq!(end_of(&w, w.refused, nov(22)).await, nov(22), "{code}");
        w.db.drop_database().await;
    }
}

/// The job comes first: until it commits nobody locks the run, and then the lock finds the leave that changed.
#[tokio::test]
async fn nobody_locks_the_run_while_a_change_is_applied() {
    let w = world().await;
    sick_in_november(&w).await;
    let run = run_of(&w, MONTH).await;
    super::send(&w, run).await.unwrap();
    approve(&w, run).await;
    let sent = shortened_to_one_day(&w, w.refused, nov(22)).await;

    let mut job = w.db.app_worker().begin_tenant(&w.tenant).await.unwrap();
    let applied = apply_in(&w, &mut job, sent).await.unwrap();
    assert_eq!(applied, Some(LeaveStatus::Approved));
    let mut locking = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let held = sqlx::query("SELECT id FROM payroll_runs WHERE id = $1 FOR UPDATE NOWAIT")
        .bind(run)
        .execute(&mut *locking)
        .await
        .unwrap_err();
    let code = held.as_database_error().and_then(|error| error.code());
    assert_eq!(code.as_deref(), Some("55P03"));
    locking.rollback().await.unwrap();
    job.commit().await.unwrap();

    let refused = payroll::runs::lock(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap_err();
    assert!(
        refusal(&refused).contains(&("employee:E3", "LEAVE_CHANGED")),
        "{refused:?}"
    );
    w.db.drop_database().await;
}

/// The run was locked after the last approval: the sick leave and the payslip stay as they are, and HR is told why.
#[tokio::test]
async fn a_change_of_sick_leave_is_not_applied_once_its_run_is_locked() {
    let w = world().await;
    sick_in_november(&w).await;
    let run = run_of(&w, MONTH).await;
    super::send(&w, run).await.unwrap();
    let sent = shortened_to_one_day(&w, w.refused, nov(22)).await;
    approve_and_lock(&w, run).await.unwrap();
    let before = payslip(&w, run, w.refused).await;
    assert_eq!(
        line(&before, "SICK_LEAVE_REDUCED").map(|one| one.0),
        Some(Some(3))
    );
    let module = leave::Leave::new(w.db.app_user().clone(), w.clock.clone());
    let hr = caller(&w.hr);
    let balances = async || {
        leave::balances::get(&module, &hr, w.refused, None)
            .await
            .unwrap()
            .items
    };
    let balance = balances().await;

    for done in [Some(LeaveStatus::Cancelled), None] {
        assert_eq!(apply(&w, sent).await.unwrap(), done);
    }
    assert_eq!(status_of(&w, sent.0).await, "CANCELLED");
    assert_eq!(end_of(&w, w.refused, nov(22)).await, nov(24));
    assert_eq!(balances().await, balance);
    assert_eq!(payslip(&w, run, w.refused).await, before);
    let admin = w.db.admin_pool().await;
    let told: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT recipient_membership_id, params->>'state' FROM notifications WHERE kind = 'LEAVE_CHANGE_NOT_APPLIED'",
    )
    .fetch_all(&admin)
    .await
    .unwrap();
    admin.close().await;
    assert!(
        told.contains(&(w.hr.membership_id, "PAYROLL_LOCKED".to_owned())),
        "{told:?}"
    );
    w.db.drop_database().await;
}
