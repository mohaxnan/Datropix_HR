//! A loan request or an early payment that is sent twice is stored once (T-0279 S3, `loans::repeat`, migration 0144).

use super::*;
use loans::loans::EarlySettlement;

async fn ask(w: &World, who: &Principal, input: &LoanInput) -> Result<Loan, kernel::AppError> {
    loans::loans::request(&w.loans, &caller(who), &meta(), input).await
}

async fn settle(
    w: &World,
    who: &Principal,
    loan: Uuid,
    input: &SettleInput,
) -> Result<EarlySettlement, kernel::AppError> {
    loans::lifecycle::settle(&w.loans, &caller(who), &meta(), loan, Some(input)).await
}

#[track_caller]
fn reused<T: std::fmt::Debug>(answer: Result<T, kernel::AppError>) {
    let error = answer.unwrap_err();
    let detail = &error.details[0];
    assert_eq!(
        (error.code, detail.field.as_str(), detail.code.as_str()),
        (
            ErrorCode::Conflict,
            "idempotency_key",
            loans::repeat::KEY_REUSED
        )
    );
}

/// Loans, approval requests and payments of the company.
async fn stored(w: &World) -> (i64, i64, i64) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query_as(
        "SELECT (SELECT count(*) FROM loans), (SELECT count(*) FROM approval_requests), \
                (SELECT count(*) FROM loan_payments)",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap()
}

/// Another company that used `key` for a loan and for a payment before.
async fn used_elsewhere(w: &World, key: Uuid) {
    let there = stranger(w).await;
    let mut tx = w.db.app_user().begin_tenant(&there.tenant).await.unwrap();
    sqlx::query(
        "WITH e AS (INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', 'E') RETURNING id), \
              p AS (INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
                    family_name_en, nationality, gender, hire_date, legal_entity_id) \
                    SELECT $1, 'EL01', 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', DATE '2020-01-01', id \
                    FROM e RETURNING id), \
              l AS (INSERT INTO loans (tenant_id, employee_id, kind, principal, installment_count, first_month, \
                    idempotency_key, request_hash) \
                    SELECT $1, id, 'LOAN', 100000, 1, DATE '2026-12-01', $2, sha256('x'::bytea) FROM p RETURNING id) \
         INSERT INTO loan_payments (tenant_id, loan_id, amount, paid_on, method, effect, recorded_by_membership_id, \
             idempotency_key, request_hash) \
         SELECT $1, id, 1000, DATE '2026-12-10', 'CASH', 'FULL', $3, $2, sha256('x'::bytea) FROM l",
    )
    .bind(there.tenant.tenant_id.as_uuid())
    .bind(key)
    .bind(there.membership_id)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn a_request_sent_again_is_the_same_loan() {
    let w = world().await;
    let key = Uuid::now_v7();
    used_elsewhere(&w, key).await;
    let wanted = LoanInput {
        note: Some("Synthetic description".into()),
        idempotency_key: Some(key),
        ..input(None, 60_000, 3, "2027-03")
    };
    let made = ask(&w, &w.staff, &wanted).await.unwrap();
    assert_eq!(stored(&w).await, (1, 1, 0));
    // The same content, also with himself named and blanks around the text.
    let same = LoanInput {
        employee_id: Some(w.senior),
        note: Some("  Synthetic description ".into()),
        ..wanted.clone()
    };
    assert!(!made.repeated);
    let stored_then = Loan {
        repeated: true,
        ..made.clone()
    };
    for input in [&wanted, &same] {
        assert_eq!(ask(&w, &w.staff, input).await.unwrap(), stored_then);
    }
    // The answer names `repeated` only when it is one.
    let told = |loan: &Loan| serde_json::to_value(loan).unwrap().get("repeated").cloned();
    assert_eq!(
        (told(&made), told(&stored_then)),
        (None, Some(serde_json::Value::Bool(true)))
    );
    // Added to since: the repeat holds the addition, without the name on his own loan.
    let more = loans::additions::LoanAdditionInput {
        guarantor_names: None,
        note: Some("Synthetic addition".into()),
    };
    loans::additions::add(&w.loans, &caller(&w.hr), &meta(), made.id, &more)
        .await
        .unwrap();
    let again = ask(&w, &w.staff, &wanted).await.unwrap();
    assert_eq!(again.additions.len(), 1);
    assert_eq!(again.additions[0].text, "Synthetic addition");
    assert!(again.additions[0].added_by.is_none());
    // Other content, another person who sends it, another employee.
    let other = LoanInput {
        principal: Money::from_halalas(60_001),
        ..wanted.clone()
    };
    reused(ask(&w, &w.staff, &other).await);
    reused(ask(&w, &w.hr, &same).await);
    reused(ask(&w, &w.hr, &wanted).await);
    assert_eq!(stored(&w).await, (1, 1, 0));
    // Content is checked as before when the key is new.
    let bad = LoanInput {
        idempotency_key: Some(Uuid::now_v7()),
        ..input(None, 60_000, 3, "2026-01")
    };
    let refused = ask(&w, &w.staff, &bad).await.unwrap_err();
    assert_eq!(refused.details[0].code, "IN_THE_PAST");

    // The right is gone: the repeat tells nothing.
    let without = access::Caller {
        principal: w.staff,
        access: &access::DenyAll,
    };
    let refused = loans::loans::request(&w.loans, &without, &meta(), &wanted).await;
    assert_eq!(refused.unwrap_err().code, ErrorCode::Forbidden);

    // Cancelled since: the answer is that loan, not a new one.
    let approval = made.approval_request_id.unwrap();
    let no_comment = approvals::requests::CancelInput { comment: None };
    approvals::requests::cancel(
        &w.loans.approvals,
        &caller(&w.staff),
        &meta(),
        approval,
        &no_comment,
    )
    .await
    .unwrap();
    drain(&w).await;
    let again = ask(&w, &w.staff, &wanted).await.unwrap();
    assert_eq!((again.id, again.status), (made.id, LoanStatus::Cancelled));
    // Without a key every request is a new one, as before.
    let plain = LoanInput {
        idempotency_key: None,
        ..wanted
    };
    let (one, two) = (
        ask(&w, &w.staff, &plain).await.unwrap(),
        ask(&w, &w.staff, &plain).await.unwrap(),
    );
    assert_ne!(one.id, two.id);
    w.db.drop_database().await;
}

#[tokio::test]
async fn two_requests_at_the_same_moment_are_one_loan() {
    let w = world().await;
    let wanted = LoanInput {
        idempotency_key: Some(Uuid::now_v7()),
        ..input(None, 60_000, 3, "2027-03")
    };
    let (one, two) = tokio::join!(ask(&w, &w.staff, &wanted), ask(&w, &w.staff, &wanted));
    let (one, two) = (one.unwrap(), two.unwrap());
    assert_eq!(one.id, two.id);
    assert!(one.repeated != two.repeated);
    assert_eq!(stored(&w).await, (1, 1, 0));
    // One key for two people at once: one of the two is refused, and nothing of it is left.
    let of = |who: Uuid| LoanInput {
        idempotency_key: Some(Uuid::from_u128(7)),
        ..input(Some(who), 60_000, 3, "2027-03")
    };
    let (senior, junior) = (of(w.senior), of(w.junior));
    let (one, two) = tokio::join!(ask(&w, &w.officer, &senior), ask(&w, &w.officer, &junior));
    assert!(one.is_ok() != two.is_ok());
    reused(if one.is_ok() { two } else { one });
    assert_eq!(stored(&w).await, (2, 2, 0));
    w.db.drop_database().await;
}

#[tokio::test]
async fn an_early_payment_sent_again_is_the_same_payment() {
    let w = world().await;
    let loan = march_loan(&w).await;
    let key = Uuid::now_v7();
    used_elsewhere(&w, key).await;
    let part = SettleInput {
        effect: Some(SettleEffect::SmallerInstallments),
        note: Some("Synthetic note".into()),
        idempotency_key: Some(key),
        ..payment(&loan, 150_000, None)
    };
    let first = settle(&w, &w.hr, loan.id, &part).await.unwrap();
    assert_eq!(first.loan.outstanding.halalas(), 150_000);
    // The lost answer, and the form that was closed, opened again and read the new plan (#1029).
    let reopened = SettleInput {
        schedule_version: first.loan.schedule_version,
        ..part.clone()
    };
    assert!(!first.repeated);
    let stored_then = EarlySettlement {
        repeated: true,
        ..first.clone()
    };
    for input in [&part, &reopened] {
        assert_eq!(
            settle(&w, &w.hr, loan.id, input).await.unwrap(),
            stored_then
        );
    }
    let (_, _, payments) = stored(&w).await;
    assert_eq!(payments, 1);
    for other in [
        SettleInput {
            amount: Some(Money::from_halalas(100_000)),
            ..reopened.clone()
        },
        SettleInput {
            amount: None,
            ..reopened.clone()
        },
        SettleInput {
            note: None,
            ..reopened.clone()
        },
    ] {
        reused(settle(&w, &w.hr, loan.id, &other).await);
    }
    reused(settle(&w, &w.owner, loan.id, &reopened).await);

    // The right is gone: the repeat tells nothing.
    let without = access::Caller {
        principal: w.hr,
        access: &access::DenyAll,
    };
    let refused = loans::lifecycle::settle(&w.loans, &without, &meta(), loan.id, Some(&part)).await;
    assert_eq!(refused.unwrap_err().code, ErrorCode::Forbidden);

    // Two at the same moment, of the rest: one payment closes the loan, both answers say so.
    let rest = SettleInput {
        idempotency_key: Some(Uuid::now_v7()),
        ..payment(&first.loan, 150_000, None)
    };
    let (one, two) = tokio::join!(
        settle(&w, &w.hr, loan.id, &rest),
        settle(&w, &w.hr, loan.id, &rest)
    );
    let (one, two) = (one.unwrap(), two.unwrap());
    assert!(one.repeated != two.repeated);
    let repeated = one.repeated;
    let two = EarlySettlement { repeated, ..two };
    assert_eq!(one, two);
    assert_eq!(one.settled_amount.halalas(), 150_000);
    assert_eq!(one.loan.status, LoanStatus::Completed);
    let (_, _, payments) = stored(&w).await;
    assert_eq!(payments, 2);
    w.db.drop_database().await;
}
