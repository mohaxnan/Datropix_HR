//! T-0279 S3, migration 0142: the loans in the employee's file against a real PostgreSQL. Guarantors and description are sent once
//! and only added to; an early payment keeps its notes, its files and who recorded it; a new plan says what a month took before and
//! after. Synthetic data only.

use super::*;
use loans::additions::{self, LoanAdditionField, LoanAdditionInput};
use loans::paper::{LoanRequestFiles, REQUEST_FILE_OWNER_TYPE};
use loans::run_payout::{self, LoanPayoutWayInput};
use loans::settlements::{self, LoanSettlementFiles, SETTLEMENT_OWNER_TYPE};
use loans::timeline::LoanTimelineEntry;
use loans::types::{self, LoanPayoutWay, LoanType, LoanTypeInput};

fn adds(guarantors: Option<&str>, note: Option<&str>) -> LoanAdditionInput {
    LoanAdditionInput {
        guarantor_names: guarantors.map(str::to_owned),
        note: note.map(str::to_owned),
    }
}

async fn with_guarantors(w: &World) -> Loan {
    let wanted = LoanInput {
        guarantor_names: Some("  Synthetic Guarantor One, Synthetic Guarantor Two ".into()),
        note: Some("Synthetic description".into()),
        ..input(None, 300_000, 3, "2027-03")
    };
    loans::loans::request(&w.loans, &caller(&w.staff), &meta(), &wanted)
        .await
        .unwrap()
}

async fn add(
    w: &World,
    who: &Principal,
    loan: Uuid,
    input: &LoanAdditionInput,
) -> Result<Loan, kernel::AppError> {
    additions::add(&w.loans, &caller(who), &meta(), loan, input).await
}

fn first(error: &kernel::AppError) -> (ErrorCode, &str) {
    (error.code, error.details[0].code.as_str())
}

async fn history(w: &World, who: &Principal, loan: Uuid) -> Vec<LoanTimelineEntry> {
    loans::timeline::timeline(&w.loans, &caller(who), loan)
        .await
        .unwrap()
        .items
}

/// What was sent stays; the additions stand beside it with who and when, for HR by name and for the employee without.
#[tokio::test]
async fn guarantors_and_description_are_sent_once_and_only_added_to() {
    let w = world().await;
    let loan = with_guarantors(&w).await;
    let sent = Some("Synthetic Guarantor One, Synthetic Guarantor Two");
    assert_eq!(loan.guarantor_names.as_deref(), sent);
    assert!(loan.additions.is_empty());

    let more = adds(Some("Synthetic Guarantor Three"), Some("More of it"));
    let after = add(&w, &w.hr, loan.id, &more).await.unwrap();
    assert_eq!(after.guarantor_names.as_deref(), sent);
    assert_eq!(after.note.as_deref(), Some("Synthetic description"));
    let texts: Vec<_> = after
        .additions
        .iter()
        .map(|a| (a.field, a.text.as_str()))
        .collect();
    assert_eq!(
        texts,
        [
            (LoanAdditionField::Guarantors, "Synthetic Guarantor Three"),
            (LoanAdditionField::Description, "More of it"),
        ]
    );
    let by: Vec<_> = after.additions.iter().map(|a| a.added_by.clone()).collect();
    assert!(by.iter().all(|who| who.as_ref().unwrap().id == w.junior));

    // The same text again, and what was sent with the request: nothing is written twice.
    for again in [&more, &adds(sent, None)] {
        let refused = add(&w, &w.hr, loan.id, again).await.unwrap_err();
        assert_eq!(first(&refused), (ErrorCode::Conflict, "ALREADY_ADDED"));
    }
    // The employee himself and the officer do not add; HR not to his own loan.
    for who in [&w.staff, &w.officer] {
        let refused = add(&w, who, loan.id, &adds(None, Some("x"))).await;
        assert_eq!(refused.unwrap_err().code, ErrorCode::Forbidden);
    }
    let own = input(None, 100_000, 1, "2027-03");
    let own = loans::loans::request(&w.loans, &caller(&w.hr), &meta(), &own)
        .await
        .unwrap();
    let refused = add(&w, &w.hr, own.id, &adds(None, Some("x"))).await;
    assert!(refused.is_err());
    let elsewhere = stranger(&w).await;
    let refused = add(&w, &elsewhere, loan.id, &adds(None, Some("x"))).await;
    assert_eq!(refused.unwrap_err().code, ErrorCode::NotFound);

    // The list has them too; the employee sees the texts and no name.
    let page = kernel::PageRequest::new(None, None).unwrap();
    let filter = LoanFilter {
        employee_id: Some(w.senior),
        ..LoanFilter::default()
    };
    let listed = loans::loans::list(&w.loans, &caller(&w.staff), filter, &page)
        .await
        .unwrap();
    let seen = &listed.items[0];
    assert_eq!(seen.additions.len(), 2);
    assert!(seen.additions.iter().all(|a| a.added_by.is_none()));
    for (who, named) in [(&w.hr, true), (&w.staff, false)] {
        let added: Vec<_> = history(&w, who, loan.id)
            .await
            .into_iter()
            .filter(|e| e.text.is_some())
            .map(|e| (e.kind, e.actor.is_some()))
            .collect();
        assert_eq!(
            added,
            [
                (LoanEventKind::GuarantorsAdded, named),
                (LoanEventKind::DescriptionAdded, named)
            ]
        );
    }

    // The audit row names the fields, never a text.
    let mut conn = owner_tx(&w).await;
    let audited: Vec<String> = sqlx::query_scalar(
        "SELECT coalesce(before_data::text, '') || coalesce(after_data::text, '') FROM audit_events \
         WHERE entity_id = $1",
    )
    .bind(loan.id)
    .fetch_all(&mut *conn)
    .await
    .unwrap();
    assert!(audited.iter().any(|row| row.contains("GUARANTORS")));
    assert!(audited.iter().all(|row| !row.contains("Synthetic")));
    drop(conn);
    w.db.drop_database().await;
}

/// The owner of the tables in this company: RLS holds for him too.
async fn owner_tx(w: &World) -> db::TenantTx {
    db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap()
}

/// The database refuses it for every user, the owner of the tables too; an addition has no UPDATE and no DELETE.
#[tokio::test]
async fn the_database_refuses_another_guarantor_or_description() {
    let w = world().await;
    let loan = with_guarantors(&w).await;
    add(&w, &w.hr, loan.id, &adds(None, Some("More of it")))
        .await
        .unwrap();
    for change in [
        "UPDATE loans SET guarantor_names = 'Somebody else' WHERE id = $1",
        "UPDATE loans SET guarantor_names = NULL WHERE id = $1",
        "UPDATE loans SET note = 'Something else' WHERE id = $1",
        "UPDATE loans SET note = NULL WHERE id = $1",
    ] {
        let mut tx = owner_tx(&w).await;
        let refused = sqlx::query(change)
            .bind(loan.id)
            .execute(&mut *tx)
            .await
            .unwrap_err();
        let code = refused.as_database_error().and_then(|e| e.code());
        assert_eq!(code.as_deref(), Some("23514"), "{change}");
    }
    for change in [
        "UPDATE loan_additions SET body = 'Something else' WHERE loan_id = $1",
        "DELETE FROM loan_additions WHERE loan_id = $1",
    ] {
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        let refused = sqlx::query(change)
            .bind(loan.id)
            .execute(&mut *tx)
            .await
            .unwrap_err();
        let code = refused.as_database_error().and_then(|e| e.code());
        assert_eq!(code.as_deref(), Some("42501"), "{change}");
        tx.rollback().await.unwrap();
    }
    w.db.drop_database().await;
}

async fn rights(w: &World, who: &Principal, payment: Uuid) -> [Result<(), ErrorCode>; 3] {
    let mut answers = [Ok(()); 3];
    for (answer, action) in
        answers
            .iter_mut()
            .zip([FileAction::Open, FileAction::Attach, FileAction::Remove])
    {
        let mut tx = w.db.app_user().begin_tenant(&who.tenant).await.unwrap();
        *answer = LoanSettlementFiles
            .authorize(&mut tx, &caller(who), payment, action)
            .await
            .map_err(|error| error.code);
    }
    answers
}

/// A part and then the rest: each keeps its notes, its files and who recorded it, and the history says what a month took before and
/// after. The second one closes the loan and still takes its receipt; the loan is no longer added to.
#[tokio::test]
async fn a_settlement_keeps_its_notes_its_file_and_who_recorded_it() {
    let w = world().await;
    let loan = march_loan(&w).await;
    assert_eq!(loan.monthly_amount.unwrap().halalas(), 100_000);
    let months = |loan: &Loan| {
        let (first, last) = (&loan.first_deduction_month, &loan.last_deduction_month);
        (first.clone().unwrap(), last.clone().unwrap())
    };
    assert_eq!(months(&loan), ("2027-03".into(), "2027-05".into()));
    let part = SettleInput {
        effect: Some(SettleEffect::SmallerInstallments),
        note: Some(" Synthetic notes ".into()),
        ..payment(&loan, 150_000, None)
    };
    let part = loans::lifecycle::settle(&w.loans, &caller(&w.hr), &meta(), loan.id, Some(&part))
        .await
        .unwrap();
    assert_eq!(part.loan.monthly_amount.unwrap().halalas(), 50_000);
    // The money of the payment is no month of the schedule.
    assert_eq!(months(&part.loan), ("2027-03".into(), "2027-05".into()));
    let rest = payment(&part.loan, 150_000, None);
    let rest = loans::lifecycle::settle(&w.loans, &caller(&w.hr), &meta(), loan.id, Some(&rest))
        .await
        .unwrap();
    assert_eq!(rest.loan.status, LoanStatus::Completed);
    assert_eq!(rest.loan.monthly_amount.unwrap().halalas(), 50_000);

    let receipt = rest.payment_id.unwrap();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO files (tenant_id, owner_type, owner_id, file_name, content_type, size_bytes, sha256, \
         uploaded_by_membership_id) VALUES ($1, $2, $3, 'synthetic-receipt.pdf', 'application/pdf', 10, \
         sha256('synthetic'::bytea), $4)",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(SETTLEMENT_OWNER_TYPE)
    .bind(receipt)
    .bind(w.hr.membership_id)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE files SET status = 'QUARANTINED', uploaded_at = now() WHERE tenant_id = $1 AND owner_id = $2",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(receipt)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();

    for (who, named) in [(&w.hr, true), (&w.staff, false)] {
        let kept = settlements::list(&w.loans, &caller(who), loan.id)
            .await
            .unwrap()
            .items;
        assert_eq!(kept.len(), 2);
        assert_eq!(kept[0].id, part.payment_id.unwrap());
        assert_eq!(kept[0].note.as_deref(), Some("Synthetic notes"));
        assert_eq!(kept[0].effect, Some(SettleEffect::SmallerInstallments));
        assert_eq!(kept[0].file_count, 0);
        assert_eq!((kept[1].id, kept[1].effect), (receipt, None));
        assert_eq!(kept[1].amount.halalas(), 150_000);
        assert_eq!(kept[1].file_count, 1);
        let by: Vec<_> = kept
            .iter()
            .filter_map(|one| one.recorded_by.as_ref())
            .collect();
        assert_eq!(by.len(), if named { 2 } else { 0 });
        assert!(by.iter().all(|one| one.id == w.junior));

        let settled: Vec<_> = history(&w, who, loan.id)
            .await
            .into_iter()
            .filter(|e| e.kind == LoanEventKind::SettledEarly)
            .map(|e| {
                let amount = |money: Option<Money>| money.map(Money::halalas);
                (
                    amount(e.installment_before),
                    amount(e.installment_after),
                    e.actor.is_some(),
                )
            })
            .collect();
        assert_eq!(
            settled,
            [
                (Some(100_000), Some(50_000), named),
                (Some(50_000), None, named)
            ]
        );
    }

    let elsewhere = stranger(&w).await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let branch: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'فرع تجريبي', 'Synthetic Branch') \
         RETURNING id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let with = async |role: &str, scope: DataScope| {
        member(w.db.migrator(), w.db.app_user(), w.tenant, &[(role, scope)]).await
    };
    // HR of another legal entity; somebody who holds loans.loan.read alone.
    let other_hr = with("hr_admin", DataScope::LegalEntity(branch)).await;
    let reader = with("manager", DataScope::All).await;
    let (yes, no, nothing) = (Ok(()), Err(ErrorCode::Forbidden), Err(ErrorCode::NotFound));
    // Open, add, remove. The loan is closed.
    for (who, wanted, name) in [
        (&w.staff, [yes, no, no], "the employee"),
        (&w.officer, [yes, no, no], "HR officer"),
        (&w.hr, [yes; 3], "HR administrator"),
        (&reader, [no; 3], "who only reads loans"),
        (&other_hr, [nothing; 3], "HR of another legal entity"),
        (&elsewhere, [nothing; 3], "another company"),
    ] {
        assert_eq!(rights(&w, who, receipt).await, wanted, "{name}");
    }
    let seen = settlements::list(&w.loans, &caller(&reader), loan.id).await;
    assert_eq!(seen.unwrap().items[1].file_count, 1);
    for (who, wanted) in [
        (&other_hr, ErrorCode::Forbidden),
        (&elsewhere, ErrorCode::NotFound),
    ] {
        let unseen = settlements::list(&w.loans, &caller(who), loan.id).await;
        assert_eq!(unseen.unwrap_err().code, wanted);
        let refused = add(&w, who, loan.id, &adds(None, Some("x"))).await;
        assert_eq!(refused.unwrap_err().code, wanted);
    }
    let refused = add(&w, &w.hr, loan.id, &adds(None, Some("Too late"))).await;
    assert_eq!(
        first(&refused.unwrap_err()),
        (ErrorCode::Conflict, "LOAN_CLOSED")
    );
    w.db.drop_database().await;
}

/// A new plan changes what a month takes: the history has both amounts, and who did it.
#[tokio::test]
async fn a_new_plan_says_what_a_month_took_before_and_after() {
    let w = world().await;
    let loan = march_loan(&w).await;
    let plan = RescheduleInput {
        from_month: "2027-04".to_owned(),
        installment_count: Some(6),
        monthly_amount: None,
        reason: "Synthetic reschedule reason".to_owned(),
        schedule_version: loan.schedule_version,
    };
    let after = loans::lifecycle::reschedule(&w.loans, &caller(&w.hr), &meta(), loan.id, &plan)
        .await
        .unwrap();
    assert_eq!(after.monthly_amount.unwrap().halalas(), 50_000);
    assert_eq!(after.first_month, "2027-03");
    assert_eq!(after.first_deduction_month.as_deref(), Some("2027-04"));
    assert_eq!(after.last_deduction_month.as_deref(), Some("2027-09"));
    let events = history(&w, &w.hr, loan.id).await;
    let planned = events
        .iter()
        .find(|e| e.kind == LoanEventKind::Rescheduled)
        .unwrap();
    assert_eq!(planned.installment_before.unwrap().halalas(), 100_000);
    assert_eq!(planned.installment_after.unwrap().halalas(), 50_000);
    assert_eq!(planned.actor.as_ref().unwrap().id, w.junior);
    let paid = events
        .iter()
        .find(|e| e.kind == LoanEventKind::Disbursed)
        .unwrap();
    assert!(paid.actor.is_some() && paid.installment_before.is_none());
    w.db.drop_database().await;
}

/// He states what a month takes: as many months as needed, and the last one takes what is left. What he agreed to is that amount.
#[tokio::test]
async fn a_request_may_state_the_monthly_amount() {
    let w = world().await;
    let by_amount = |principal: i64, monthly: i64| LoanInput {
        installment_count: None,
        monthly_amount: Some(Money::from_halalas(monthly)),
        consent: Some(true),
        ..input(None, principal, 1, "2027-03")
    };
    let wanted = by_amount(250_000, 100_000);
    let preview = loans::loans::preview(&w.loans, &caller(&w.staff), &wanted)
        .await
        .unwrap();
    let amounts: Vec<i64> = preview
        .schedule
        .iter()
        .map(|p| p.amount.halalas())
        .collect();
    assert_eq!(amounts, [100_000, 100_000, 50_000]);
    let loan = loans::loans::request(&w.loans, &caller(&w.staff), &meta(), &wanted)
        .await
        .unwrap();
    assert_eq!(loan.installment_count, 3);
    assert_eq!(loan.monthly_amount.unwrap().halalas(), 100_000);
    assert_eq!(loan.last_deduction_month.as_deref(), Some("2027-05"));
    assert_balanced(&loan);

    // 2,000.00 and then 1,000.00 of 13,000.00: he agreed to the 2,000.00, not to half of the loan.
    let heavy = LoanInput {
        first_month: "2027-09".into(),
        ..by_amount(300_000, 200_000)
    };
    let heavy = loans::loans::request(&w.loans, &caller(&w.staff), &meta(), &heavy)
        .await
        .unwrap();
    assert_eq!(heavy.consent_check.unwrap().state, LoanConsentState::Given);
    // The approver reads the 2,000.00, not only "2 installments" (q1030-1).
    let request = heavy.approval_request_id.unwrap();
    let detail = approvals::requests::get(&w.loans.approvals, &caller(&w.owner), request)
        .await
        .unwrap();
    assert_eq!(detail.request.facts["monthly_amount"], 200_000);
    assert_eq!(detail.request.facts["installment_count"], 2);

    // More months than the company allows: the monthly amount is what has to change.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO tenant_settings (tenant_id, key, value_type, value) \
         VALUES ($1, 'loans.max_installments', 'integer', '6')",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let small = by_amount(70_000, 10_000);
    let refused = loans::loans::request(&w.loans, &caller(&w.staff), &meta(), &small)
        .await
        .unwrap_err();
    assert_eq!(refused.details[0].field, "monthly_amount");
    assert_eq!(first(&refused), (ErrorCode::ValidationFailed, "TOO_SMALL"));
    w.db.drop_database().await;
}

async fn both_ways(w: &World, default: LoanPayoutWay) -> LoanType {
    let input = LoanTypeInput {
        kind: None,
        name_ar: "سلفة تجريبية".into(),
        name_en: "Synthetic loan".into(),
        description: None,
        payout_ways: Some(vec![LoanPayoutWay::Outside, LoanPayoutWay::InRun]),
        default_payout: Some(default),
    };
    types::create(&w.loans, &caller(&w.hr), &meta(), &input)
        .await
        .unwrap()
}

/// The day a loan is to be paid by hand: kept, moved, taken away, and never with the run.
#[tokio::test]
async fn a_payout_by_hand_has_its_due_date() {
    let w = world().await;
    let both = both_ways(&w, LoanPayoutWay::Outside).await;
    let wanted = LoanInput {
        kind: both.kind,
        loan_type_id: Some(both.id),
        ..input(None, 300_000, 3, "2027-03")
    };
    let loan = loans::loans::request(&w.loans, &caller(&w.staff), &meta(), &wanted)
        .await
        .unwrap();
    assert_eq!(
        (loan.payout_way, loan.payout_due_on),
        (LoanPayoutWay::Outside, None)
    );
    let set = async |way: LoanPayoutWay, due: Option<Option<CivilDate>>| {
        let input = LoanPayoutWayInput {
            payout_way: way,
            payout_due_on: due,
        };
        run_payout::set_way(&w.loans, &caller(&w.hr), &meta(), loan.id, input)
            .await
            .map(|loan| loan.payout_due_on)
    };
    let (by_hand, day) = (LoanPayoutWay::Outside, civil(2026, 12, 20));
    assert_eq!(set(by_hand, Some(Some(day))).await.unwrap(), Some(day));
    assert_eq!(set(by_hand, None).await.unwrap(), Some(day));
    assert_eq!(set(by_hand, Some(None)).await.unwrap(), None);
    for (way, due, wanted) in [
        (by_hand, civil(2024, 6, 1), "OUT_OF_RANGE"),
        (by_hand, civil(2029, 6, 1), "OUT_OF_RANGE"),
        (LoanPayoutWay::InRun, day, "NOT_ALLOWED"),
    ] {
        let refused = set(way, Some(Some(due))).await.unwrap_err();
        assert_eq!(first(&refused), (ErrorCode::ValidationFailed, wanted));
    }
    // With the run there is none, and back by hand it does not come again.
    let later = civil(2026, 12, 27);
    assert_eq!(set(by_hand, Some(Some(day))).await.unwrap(), Some(day));
    assert_eq!(set(by_hand, Some(Some(later))).await.unwrap(), Some(later));
    assert_eq!(set(LoanPayoutWay::InRun, None).await.unwrap(), None);
    assert_eq!(set(by_hand, None).await.unwrap(), None);
    // Every change stands in the history with both dates and who (q1030-4); the same date again wrote nothing.
    for (who, named) in [(&w.hr, true), (&w.staff, false)] {
        let changed: Vec<_> = history(&w, who, loan.id)
            .await
            .into_iter()
            .filter(|e| e.kind == LoanEventKind::PayoutDueChanged)
            .map(|e| (e.due_before, e.due_after, e.actor.is_some()))
            .collect();
        assert_eq!(
            changed,
            [
                (None, Some(day), named),
                (Some(day), None, named),
                (None, Some(day), named),
                (Some(day), Some(later), named),
                (Some(later), None, named),
            ]
        );
    }
    w.db.drop_database().await;
}

/// Who may change the payout later says it with the request; the employee for himself and the officer do not, and the preview tells
/// each of them. Nothing is paid by it.
#[tokio::test]
async fn a_request_says_how_and_when_it_is_paid_out() {
    let w = world().await;
    let both = both_ways(&w, LoanPayoutWay::InRun).await;
    let day = civil(2026, 12, 20);
    let wanted =
        |who: Option<Uuid>, way: Option<LoanPayoutWay>, due: Option<CivilDate>| LoanInput {
            kind: both.kind,
            loan_type_id: Some(both.id),
            payout_way: way,
            payout_due_on: due,
            ..input(who, 60_000, 3, "2027-03")
        };
    let senior = Some(w.senior);
    let (by_hand, in_run) = (Some(LoanPayoutWay::Outside), Some(LoanPayoutWay::InRun));
    let ask = async |who: &Principal, input: &LoanInput| {
        loans::loans::request(&w.loans, &caller(who), &meta(), input).await
    };
    let seen = async |who: &Principal, input: &LoanInput| {
        loans::loans::preview(&w.loans, &caller(who), input)
            .await
            .unwrap()
            .payout
    };

    let choice = seen(&w.hr, &wanted(senior, None, None)).await.unwrap();
    assert_eq!(choice.default_payout, LoanPayoutWay::InRun);
    assert_eq!(choice.payout_ways.len(), 2);
    assert_eq!(seen(&w.officer, &wanted(senior, None, None)).await, None);
    assert_eq!(seen(&w.staff, &wanted(None, None, None)).await, None);

    for (who, input, code, field, reason) in [
        // The employee himself, and HR for himself.
        (
            &w.staff,
            wanted(None, by_hand, Some(day)),
            ErrorCode::ValidationFailed,
            "payout_way",
            "OWN_LOAN",
        ),
        (
            &w.staff,
            wanted(None, None, Some(day)),
            ErrorCode::ValidationFailed,
            "payout_due_on",
            "OWN_LOAN",
        ),
        (
            &w.hr,
            wanted(None, in_run, None),
            ErrorCode::ValidationFailed,
            "payout_way",
            "OWN_LOAN",
        ),
        (
            &w.hr,
            wanted(senior, by_hand, None),
            ErrorCode::ValidationFailed,
            "payout_due_on",
            "REQUIRED",
        ),
        (
            &w.hr,
            wanted(senior, in_run, Some(day)),
            ErrorCode::ValidationFailed,
            "payout_due_on",
            "NOT_ALLOWED",
        ),
        (
            &w.hr,
            wanted(senior, None, Some(day)),
            ErrorCode::ValidationFailed,
            "payout_due_on",
            "NOT_ALLOWED",
        ),
        (
            &w.hr,
            wanted(senior, by_hand, Some(civil(2029, 6, 1))),
            ErrorCode::ValidationFailed,
            "payout_due_on",
            "OUT_OF_RANGE",
        ),
    ] {
        let refused = ask(who, &input).await.unwrap_err();
        assert_eq!(first(&refused), (code, reason), "{field}");
        assert_eq!(refused.details[0].field, field);
    }
    let refused = ask(&w.officer, &wanted(senior, by_hand, Some(day))).await;
    assert_eq!(refused.unwrap_err().code, ErrorCode::Forbidden);
    // The ready type of the company is paid by hand only.
    let ready = LoanInput {
        loan_type_id: None,
        ..wanted(senior, in_run, None)
    };
    let refused = ask(&w.hr, &ready).await.unwrap_err();
    assert_eq!(
        first(&refused),
        (ErrorCode::ValidationFailed, "NOT_ALLOWED")
    );

    // A past day is a due date too. The loan waits for its approval, unpaid.
    let past = civil(2026, 11, 20);
    let loan = ask(&w.hr, &wanted(senior, by_hand, Some(past)))
        .await
        .unwrap();
    assert_eq!(
        (loan.payout_way, loan.payout_due_on, loan.stage),
        (
            LoanPayoutWay::Outside,
            Some(past),
            LoanStage::AwaitingApproval
        )
    );
    assert!(loan.disbursement.is_none());
    let silent = ask(&w.officer, &wanted(senior, None, None)).await.unwrap();
    assert_eq!(
        (silent.payout_way, silent.payout_due_on),
        (LoanPayoutWay::InRun, None)
    );
    w.db.drop_database().await;
}

/// A file sent before the request goes with it and stays a file of the request; somebody else's does not, and then nothing is written.
/// However clean it is, it is not his signed consent (q1030-6): that stays the signed paper.
#[tokio::test]
async fn a_request_takes_its_files_along_and_they_are_no_consent() {
    let w = world().await;
    let unsent = async |by: &Principal| -> Uuid {
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO files (tenant_id, owner_type, owner_id, file_name, content_type, size_bytes, sha256, \
             uploaded_by_membership_id) VALUES ($1, 'unsent', gen_random_uuid(), 'synthetic-paper.pdf', \
             'application/pdf', 10, sha256('synthetic'::bytea), $2) RETURNING id",
        )
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(by.membership_id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
        paper_is(&w, id, "QUARANTINED").await;
        id
    };
    let (mine, his) = (unsent(&w.staff).await, unsent(&w.hr).await);
    let with = |papers: Vec<Uuid>| LoanInput {
        file_ids: papers,
        ..input(None, 60_000, 3, "2027-03")
    };
    let ask = async |input: &LoanInput| {
        loans::loans::request(&w.loans, &caller(&w.staff), &meta(), input).await
    };
    let refused = ask(&with(vec![mine, his])).await.unwrap_err();
    assert_eq!(refused.details[0].field, "file_ids[1]");
    assert_eq!(first(&refused), (ErrorCode::ValidationFailed, "NOT_FOUND"));
    let refused = ask(&with(vec![Uuid::now_v7(); 11])).await.unwrap_err();
    assert_eq!(first(&refused), (ErrorCode::ValidationFailed, "TOO_MANY"));
    let loan = ask(&with(vec![mine])).await.unwrap();
    assert_eq!((loan.request_file_count, loan.file_count), (1, 0));
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let owner: (String, Uuid) =
        sqlx::query_as("SELECT owner_type, owner_id FROM files WHERE tenant_id = $1 AND id = $2")
            .bind(w.tenant.tenant_id.as_uuid())
            .bind(mine)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(owner, (REQUEST_FILE_OWNER_TYPE.to_owned(), loan.id));
    drop(tx);

    // 1,500.00 a month of 13,000.00 is above a tenth of the wage.
    let invoice = unsent(&w.hr).await;
    paper_is(&w, invoice, "CLEAN").await;
    let heavy = LoanInput {
        file_ids: vec![invoice],
        ..input(Some(w.senior), 300_000, 2, "2027-09")
    };
    let heavy = loans::loans::request(&w.loans, &caller(&w.hr), &meta(), &heavy)
        .await
        .unwrap();
    assert_eq!(heavy.request_file_count, 1);
    assert_eq!(
        heavy.consent_check.unwrap().state,
        LoanConsentState::Missing
    );
    let signed = add_paper(&w, heavy.id).await;
    paper_is(&w, signed, "CLEAN").await;
    let heavy = loans::loans::get(&w.loans, &caller(&w.hr), heavy.id)
        .await
        .unwrap();
    assert_eq!((heavy.request_file_count, heavy.file_count), (1, 1));
    assert_eq!(
        heavy.consent_check.unwrap().state,
        LoanConsentState::SignedPaper
    );
    // Opened, added and removed by whom the signed papers are.
    let stranger = stranger(&w).await;
    for (who, action, wanted) in [
        (&w.staff, FileAction::Open, Ok(())),
        (&w.staff, FileAction::Remove, Err(ErrorCode::Forbidden)),
        (&w.officer, FileAction::Open, Ok(())),
        (&w.hr, FileAction::Remove, Ok(())),
        (&stranger, FileAction::Open, Err(ErrorCode::NotFound)),
    ] {
        let mut tx = w.db.app_user().begin_tenant(&who.tenant).await.unwrap();
        let answer = LoanRequestFiles
            .authorize(&mut tx, &caller(who), loan.id, action)
            .await;
        assert_eq!(answer.map_err(|error| error.code), wanted, "{action:?}");
    }
    w.db.drop_database().await;
}
