//! T-0290 S-G (migration 0158): additions, deductions, edited amounts, remarks and files of a draft settlement.

use approvals::requests::{Decision, DecisionInput};
use approvals::stand_in::{
    ApproveNext, ApproveRefusal, DecideForInput, HandOverInput, decide_for, hand_over,
};
use eos::settlement_amounts::{
    self as amounts, SettlementAmountInput, SettlementAmountPart, SettlementEntryInput,
    SettlementEntryUpdate,
};
use eos::settlement_remarks::{
    self as remarks, PartFiles, SettlementRemarkInput, SettlementRemarkUpdate,
};
use eos::settlements::SettlementCustodyInput;
use files::{FileAction, FileOwner};
use payroll::entry_ways::EntryPaymentWay;
use payroll::runs::EntryKind;

use super::*;

const FACT_CHECK: &str = include_str!("../../../../bins/api/ops/builtin_request_facts.sql");

fn warned(s: &Settlement, code: &str) -> bool {
    s.warnings.iter().any(|w| w == code)
}

fn sar(halalas: i64) -> Money {
    Money::from_halalas(halalas)
}

async fn first_item(w: &World, settlement: Uuid, kind: EntryKind) -> String {
    let offered = amounts::offered(&w.eos, &caller(&w.hr), settlement, kind, None).await;
    offered.unwrap().items[0].code.clone()
}

async fn entry(w: &World, settlement: Uuid, kind: EntryKind, amount: i64) -> SettlementEntryInput {
    SettlementEntryInput {
        kind,
        code: first_item(w, settlement, kind).await,
        amount: sar(amount),
        note: Some("synthetic private note".to_owned()),
        payment_way: None,
        idempotency_key: Uuid::now_v7(),
    }
}

fn set(part: SettlementAmountPart, amount: Option<i64>, seen: Money) -> SettlementAmountInput {
    SettlementAmountInput {
        part,
        amount: amount.map(sar),
        reason: "synthetic agreed reason".to_owned(),
        seen_calculated: seen,
        expected_edit_id: None,
        accept_below_calculated: false,
    }
}

/// What the list of what waits for `who` says about `request`, which is in it.
async fn refusal_in_list(w: &World, who: &Principal, request: Uuid) -> Option<ApproveRefusal> {
    let page = kernel::PageRequest::new(None, None).unwrap();
    let list = approvals::requests::inbox(&w.eos.approvals, &caller(who), &page).await;
    let mut items = list.unwrap().items.into_iter();
    items.find(|one| one.id == request).unwrap().approve_refusal
}

/// The lines and the entries together are the net.
fn adds_up(s: &Settlement) -> bool {
    let signed = |earns: bool, amount: i64| if earns { amount } else { -amount };
    let lines = s
        .lines
        .iter()
        .map(|l| signed(l.kind == EosLineKind::Earning, l.amount));
    let entries = s
        .entries
        .iter()
        .filter(|e| e.payment_way != Some(EntryPaymentWay::OutsideRun))
        .map(|e| signed(e.kind == EntryKind::Addition, e.amount.halalas()));
    lines.chain(entries).sum::<i64>() == s.net_amount.halalas()
}

/// The stored row agrees with what hangs on it (q0160-2): each total is the sum of its entries, and an edited part is paid as it was
/// edited last. The database does not check this itself.
async fn stored_agrees(w: &World, settlement: Uuid) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let (additions, deductions, award, leave): (i64, i64, i64, i64) = sqlx::query_as(
        "SELECT additions_total, deductions_total, award_amount, leave_encashment FROM eos_settlements WHERE id = $1",
    )
    .bind(settlement)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let sums: (i64, i64) = sqlx::query_as(
        "SELECT coalesce(sum(amount) FILTER (WHERE kind = 'ADDITION' AND payment_way IS DISTINCT FROM 'OUTSIDE_RUN'), 0)::bigint, \
                coalesce(sum(amount) FILTER (WHERE kind = 'DEDUCTION'), 0)::bigint \
         FROM eos_settlement_entries WHERE settlement_id = $1",
    )
    .bind(settlement)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!((additions, deductions), sums);
    for (part, paid) in [("AWARD", award), ("LEAVE", leave)] {
        let edited: Option<Option<i64>> = sqlx::query_scalar(
            "SELECT amount FROM eos_settlement_edits WHERE settlement_id = $1 AND part = $2 \
             ORDER BY edited_at DESC, id DESC LIMIT 1",
        )
        .bind(settlement)
        .bind(part)
        .fetch_optional(&mut *tx)
        .await
        .unwrap();
        if let Some(Some(amount)) = edited {
            assert_eq!(amount, paid, "{part}");
        }
    }
}

pub(super) async fn became_employee(w: &World, employee: Uuid, principal: &Principal) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE employees SET membership_id = $2 WHERE id = $1")
        .bind(employee)
        .bind(principal.membership_id)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

/// An addition and a deduction move the net and nothing else; the same save sent again stores nothing; a stale version, another
/// company, a reader and a sent settlement are refused. No text reaches the audit.
#[tokio::test]
async fn additions_and_deductions_are_part_of_the_net() {
    let w = world().await;
    let hr = caller(&w.hr);
    let worker = employee(&w, "S701", "INDEFINITE").await;
    let draft = settle(&w, worker, TerminationType::ContractEnd).await;
    assert!(draft.entries.is_empty() && adds_up(&draft));
    assert_eq!(draft.award_calculated, draft.award_amount);
    assert_eq!(draft.leave_calculated, draft.leave_encashment);

    let bonus = entry(&w, draft.id, EntryKind::Addition, 120_000).await;
    let with = amounts::add_entry(&w.eos, &hr, &meta(), draft.id, &bonus)
        .await
        .unwrap();
    assert_eq!(
        with.net_amount.halalas(),
        draft.net_amount.halalas() + 120_000
    );
    assert_eq!(
        (with.award_amount, with.leave_encashment, with.wage_base),
        (draft.award_amount, draft.leave_encashment, draft.wage_base)
    );
    assert!(adds_up(&with));
    let again = amounts::add_entry(&w.eos, &hr, &meta(), draft.id, &bonus)
        .await
        .unwrap();
    assert_eq!(again.entries.len(), 1);
    let other = SettlementEntryInput {
        amount: sar(1),
        ..bonus.clone()
    };
    let error = amounts::add_entry(&w.eos, &hr, &meta(), draft.id, &other)
        .await
        .unwrap_err();
    refused(&error, ErrorCode::Conflict, "idempotency_key", "KEY_REUSED");

    let taken = entry(&w, draft.id, EntryKind::Deduction, 50_000).await;
    let both = amounts::add_entry(&w.eos, &hr, &meta(), draft.id, &taken)
        .await
        .unwrap();
    assert_eq!(
        both.net_amount.halalas(),
        draft.net_amount.halalas() + 70_000
    );
    assert_eq!(
        (both.additions_total, both.deductions_total),
        (sar(120_000), sar(50_000))
    );

    stored_agrees(&w, draft.id).await;

    // A recalculation keeps them.
    let recalculated =
        settlements::recalculate(&w.eos, &hr, &meta(), draft.id, &RecalculateInput::default())
            .await
            .unwrap();
    assert_eq!(recalculated.net_amount, both.net_amount);

    let added = &both.entries[0];
    let change = |version| SettlementEntryUpdate {
        amount: sar(100_000),
        note: None,
        payment_way: None,
        expected_version: version,
    };
    let ids = (draft.id, added.id);
    let error = amounts::change_entry(&w.eos, &hr, &meta(), ids, &change(7))
        .await
        .unwrap_err();
    refused(
        &error,
        ErrorCode::Conflict,
        "expected_version",
        "STALE_VERSION",
    );
    let changed = amounts::change_entry(&w.eos, &hr, &meta(), ids, &change(1))
        .await
        .unwrap();
    assert_eq!(changed.additions_total, sar(100_000));
    stored_agrees(&w, draft.id).await;
    assert_eq!(changed.entries[0].version, 2);
    assert_eq!(changed.entries[0].note, None);

    // Overtime, an unknown item and a reader.
    for (kind, code, field, what) in [
        (EntryKind::Overtime, "X", "kind", "NOT_ALLOWED"),
        (EntryKind::Addition, "NO_SUCH_ITEM", "code", "NOT_FOUND"),
    ] {
        let input = SettlementEntryInput {
            kind,
            code: code.to_owned(),
            idempotency_key: Uuid::now_v7(),
            ..bonus.clone()
        };
        let error = amounts::add_entry(&w.eos, &hr, &meta(), draft.id, &input)
            .await
            .unwrap_err();
        refused(&error, ErrorCode::ValidationFailed, field, what);
    }
    let fresh = SettlementEntryInput {
        idempotency_key: Uuid::now_v7(),
        ..bonus.clone()
    };
    let officer = amounts::add_entry(&w.eos, &caller(&w.officer), &meta(), draft.id, &fresh).await;
    assert_eq!(officer.unwrap_err().code, ErrorCode::Forbidden);
    let stranger =
        amounts::add_entry(&w.eos, &caller(&w.stranger), &meta(), draft.id, &fresh).await;
    assert_eq!(stranger.unwrap_err().code, ErrorCode::NotFound);

    let without = amounts::delete_entry(&w.eos, &hr, &meta(), ids, 2)
        .await
        .unwrap();
    assert_eq!(
        without.net_amount.halalas(),
        draft.net_amount.halalas() - 50_000
    );

    stored_agrees(&w, draft.id).await;

    // Whatever writes an entry holds the settlement until it commits, so it is not sent in between (q0160-1).
    let mut writing = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("DELETE FROM eos_settlement_entries WHERE settlement_id = $1")
        .bind(draft.id)
        .execute(&mut *writing)
        .await
        .unwrap();
    let held = "SELECT $3::uuid FROM eos_settlements WHERE tenant_id = $1 AND id = $2 FOR NO KEY UPDATE NOWAIT";
    assert_eq!(
        sqlstate_of(&w, held, draft.id).await.as_deref(),
        Some("55P03")
    );
    drop(writing);

    // Sent: the module and the database both refuse a change.
    settlements::submit(&w.eos, &hr, &meta(), draft.id)
        .await
        .unwrap();
    let error = amounts::add_entry(&w.eos, &hr, &meta(), draft.id, &fresh)
        .await
        .unwrap_err();
    refused(&error, ErrorCode::Conflict, "status", "NOT_DRAFT");
    for sql in [
        "DELETE FROM eos_settlement_entries WHERE tenant_id = $1 AND settlement_id = $2 AND $3::uuid IS NOT NULL",
        "UPDATE eos_settlement_entries SET amount = 1 WHERE tenant_id = $1 AND settlement_id = $2 AND $3::uuid IS NOT NULL",
        "INSERT INTO eos_settlement_edits (tenant_id, settlement_id, part, calculated, amount, reason, edited_by_membership_id) \
         VALUES ($1, $2, 'AWARD', 5, 1, 'synthetic reason', $3)",
        "INSERT INTO eos_settlement_remarks (tenant_id, settlement_id, body, idempotency_key, created_by_membership_id) \
         VALUES ($1, $2, 'synthetic', gen_random_uuid(), $3)",
    ] {
        assert_eq!(
            sqlstate_of(&w, sql, draft.id).await.as_deref(),
            Some("23514"),
            "{sql}"
        );
    }
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let audited: Vec<String> = sqlx::query_scalar(
        "SELECT coalesce(before_data::text, '') || coalesce(after_data::text, '') FROM audit_events WHERE action LIKE 'eos.settlement.entry_%'",
    )
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    assert_eq!(audited.len(), 4);
    assert!(
        audited
            .iter()
            .all(|row| !row.contains("synthetic private note"))
    );
}

/// The award is set below the calculated one: refused until the caller says he saw that, then paid, with both amounts beside each
/// other, in the history and in the request of the approver. An amount made for another calculated one is not sent.
#[tokio::test]
async fn an_edited_amount_stands_beside_the_calculated_one() {
    let w = world().await;
    let hr = caller(&w.hr);
    let worker = employee(&w, "S702", "INDEFINITE").await;
    let draft = settle(&w, worker, TerminationType::ContractEnd).await;
    let by_law = draft.award_calculated;
    assert!(by_law.halalas() > 1_000_000);
    let less = by_law.halalas() - 250_000;
    let mut input = set(SettlementAmountPart::Award, Some(less), by_law);

    let error = amounts::set_amount(&w.eos, &hr, &meta(), draft.id, &input)
        .await
        .unwrap_err();
    refused(&error, ErrorCode::Conflict, "amount", "BELOW_CALCULATED");
    input.accept_below_calculated = true;
    for (reason, seen, kind, field, code) in [
        (
            "too short",
            by_law,
            ErrorCode::ValidationFailed,
            "reason",
            "LENGTH",
        ),
        (
            "synthetic agreed reason",
            sar(1),
            ErrorCode::Conflict,
            "seen_calculated",
            "AMOUNTS_CHANGED",
        ),
    ] {
        let bad = SettlementAmountInput {
            reason: reason.to_owned(),
            seen_calculated: seen,
            ..input.clone()
        };
        let error = amounts::set_amount(&w.eos, &hr, &meta(), draft.id, &bad)
            .await
            .unwrap_err();
        refused(&error, kind, field, code);
    }
    let same = set(SettlementAmountPart::Award, None, by_law);
    let error = amounts::set_amount(&w.eos, &hr, &meta(), draft.id, &same)
        .await
        .unwrap_err();
    refused(
        &error,
        ErrorCode::ValidationFailed,
        "amount",
        "NOTHING_TO_UNDO",
    );

    let edited = amounts::set_amount(&w.eos, &hr, &meta(), draft.id, &input)
        .await
        .unwrap();
    assert_eq!(edited.award_amount, sar(less));
    assert_eq!(edited.award_calculated, by_law);
    assert_eq!(
        edited.net_amount.halalas(),
        draft.net_amount.halalas() - 250_000
    );
    assert!(adds_up(&edited));
    let edit = edited.award_edit.clone().unwrap();
    assert_eq!((edit.amount, edit.made_for), (sar(less), by_law));
    assert_eq!(
        (edit.below_calculated, edit.outdated),
        (sar(250_000), false)
    );
    // The same again stores nothing.
    amounts::set_amount(&w.eos, &hr, &meta(), draft.id, &input)
        .await
        .unwrap();

    // Somebody else opened it before that: his amount does not replace this one in silence, nor does his way back (q1092-6).
    for amount in [Some(less + 1), None] {
        let blind = SettlementAmountInput {
            amount: amount.map(sar),
            ..input.clone()
        };
        let error = amounts::set_amount(&w.eos, &hr, &meta(), draft.id, &blind)
            .await
            .unwrap_err();
        refused(
            &error,
            ErrorCode::Conflict,
            "expected_edit_id",
            "STALE_VERSION",
        );
    }
    let seen = settlements::get(&w.eos, &hr, draft.id).await.unwrap();
    assert_eq!(seen.award_edit.unwrap().id, edit.id);

    // More than the calculated leave pay needs no confirmation.
    let more = draft.leave_calculated.halalas() + 10_000;
    let leave = set(
        SettlementAmountPart::Leave,
        Some(more),
        draft.leave_calculated,
    );
    let edited = amounts::set_amount(&w.eos, &hr, &meta(), draft.id, &leave)
        .await
        .unwrap();
    assert_eq!(edited.leave_encashment, sar(more));
    assert!(adds_up(&edited));
    stored_agrees(&w, draft.id).await;

    let history = amounts::history(&w.eos, &hr, draft.id).await.unwrap().items;
    let rows: Vec<(SettlementAmountPart, Money, bool)> = history
        .iter()
        .map(|row| (row.part, row.amount, row.is_calculated))
        .collect();
    assert_eq!(
        rows,
        [
            (SettlementAmountPart::Award, by_law, true),
            (SettlementAmountPart::Award, sar(less), false),
            (SettlementAmountPart::Leave, draft.leave_calculated, true),
            (SettlementAmountPart::Leave, sar(more), false),
        ]
    );
    assert_eq!(history[0].reason, None);
    assert_eq!(
        history[1].reason.as_deref(),
        Some("synthetic agreed reason")
    );

    // His wage rises: another calculated award, the edit is no longer trusted.
    raise_other_allowance(&w, worker, 90_000).await;
    let moved =
        settlements::recalculate(&w.eos, &hr, &meta(), draft.id, &RecalculateInput::default())
            .await
            .unwrap();
    assert_eq!(moved.award_amount, sar(less));
    assert!(moved.award_calculated > by_law);
    assert!(warned(&moved, "EDIT_OUTDATED"));
    assert!(moved.award_edit.as_ref().unwrap().outdated);
    let error = settlements::submit(&w.eos, &hr, &meta(), draft.id)
        .await
        .unwrap_err();
    refused(&error, ErrorCode::Conflict, "award", "EDIT_OUTDATED");
    for (part, amount, seen) in [
        (
            SettlementAmountPart::Award,
            Some(less),
            moved.award_calculated,
        ),
        (SettlementAmountPart::Leave, None, moved.leave_calculated),
    ] {
        let mut input = set(part, amount, seen);
        input.accept_below_calculated = true;
        let standing = match part {
            SettlementAmountPart::Leave => moved.leave_edit.as_ref(),
            _ => moved.award_edit.as_ref(),
        };
        input.expected_edit_id = standing.map(|edit| edit.id);
        amounts::set_amount(&w.eos, &hr, &meta(), draft.id, &input)
            .await
            .unwrap();
    }
    let bonus = entry(&w, draft.id, EntryKind::Addition, 7_000).await;
    amounts::add_entry(&w.eos, &hr, &meta(), draft.id, &bonus)
        .await
        .unwrap();
    let sent = settlements::submit(&w.eos, &hr, &meta(), draft.id)
        .await
        .unwrap();
    assert!(sent.leave_edit.is_none());
    stored_agrees(&w, draft.id).await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let facts: serde_json::Value =
        sqlx::query_scalar("SELECT facts FROM approval_requests WHERE id = $1")
            .bind(sent.approval_request_id)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    drop(tx);
    assert_eq!(
        facts,
        serde_json::json!({
            "termination_type": "CONTRACT_END", "service_days": sent.service_days,
            "net_amount": sent.net_amount, "award_calculated": sent.award_calculated, "award_edited": less,
            "award_below_calculated": sent.award_calculated.halalas() - less, "settlement_additions": 7_000,
        })
    );
    let mut tx = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    let differs = sqlx::query(FACT_CHECK).fetch_all(&mut *tx).await.unwrap();
    assert!(differs.is_empty(), "the facts are those of the record");
    drop(tx);
    // Append-only.
    for sql in [
        "UPDATE eos_settlement_edits SET amount = 1 WHERE tenant_id = $1 AND settlement_id = $2 AND $3::uuid IS NOT NULL",
        "DELETE FROM eos_settlement_edits WHERE tenant_id = $1 AND settlement_id = $2 AND $3::uuid IS NOT NULL",
    ] {
        assert_eq!(
            sqlstate_of(&w, sql, draft.id).await.as_deref(),
            Some("42501")
        );
    }
}

/// Point 18: an addition takes the payout way of its item, HR may choose the other one, and what is paid outside is in no total and told to
/// the approver. One from before the ways is paid with the settlement.
#[tokio::test]
async fn an_addition_is_paid_with_the_settlement_or_outside_it() {
    let w = world().await;
    let hr = caller(&w.hr);
    let worker = employee(&w, "S705", "INDEFINITE").await;
    let draft = settle(&w, worker, TerminationType::ContractEnd).await;
    let add = async |code: &str, amount, way| {
        let input = SettlementEntryInput {
            code: code.to_owned(),
            payment_way: way,
            ..entry(&w, draft.id, EntryKind::Addition, amount).await
        };
        amounts::add_entry(&w.eos, &hr, &meta(), draft.id, &input).await
    };
    let (inside, outside) = (EntryPaymentWay::InRun, EntryPaymentWay::OutsideRun);
    let net = draft.net_amount.halalas();
    let sums = |s: &Settlement| {
        assert!(adds_up(s));
        let (with, beside) = (s.additions_total, s.additions_outside_total);
        (
            s.net_amount.halalas() - net,
            with.halalas(),
            beside.halalas(),
        )
    };
    // The way of the item when nobody chooses: an expense claim is paid outside until somebody states something else.
    let claim = add("ADD_READY_EXPENSE_CLAIM", 4_000, None).await.unwrap();
    assert_eq!(claim.entries[0].payment_way, Some(outside));
    assert_eq!(sums(&claim), (0, 0, 4_000));
    add("BONUS", 1_000, None).await.unwrap();
    let both = add("BONUS", 200, Some(outside)).await.unwrap();
    assert_eq!(sums(&both), (1_000, 1_000, 4_200));
    stored_agrees(&w, draft.id).await;

    let change = |amount, way, version| SettlementEntryUpdate {
        amount: sar(amount),
        note: None,
        payment_way: way,
        expected_version: version,
    };
    let key = (draft.id, claim.entries[0].id);
    for (way, version, expected) in [
        (Some(inside), 1, (5_000, 5_000, 200)),
        (None, 2, (5_000, 5_000, 200)),
        (Some(outside), 3, (1_000, 1_000, 4_200)),
    ] {
        let input = change(4_000, way, version);
        let after = amounts::change_entry(&w.eos, &hr, &meta(), key, &input)
            .await
            .unwrap();
        assert_eq!(sums(&after), expected);
    }

    // A deduction has no way.
    let taken = SettlementEntryInput {
        payment_way: Some(inside),
        ..entry(&w, draft.id, EntryKind::Deduction, 50).await
    };
    let error = amounts::add_entry(&w.eos, &hr, &meta(), draft.id, &taken)
        .await
        .unwrap_err();
    refused(
        &error,
        ErrorCode::ValidationFailed,
        "payment_way",
        "NOT_ALLOWED",
    );

    // As the release before wrote it.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE eos_settlement_entries SET payment_way = NULL WHERE id = $1")
        .bind(both.entries[1].id)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let old = settlements::get(&w.eos, &hr, draft.id).await.unwrap();
    assert_eq!(old.entries[1].payment_way, Some(inside));
    assert_eq!(sums(&old), (1_000, 1_000, 4_200));

    let sent = settlements::submit(&w.eos, &hr, &meta(), draft.id)
        .await
        .unwrap();
    let mut tx = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    let facts: serde_json::Value =
        sqlx::query_scalar("SELECT facts FROM approval_requests WHERE id = $1")
            .bind(sent.approval_request_id)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(facts["settlement_additions"], 1_000);
    assert_eq!(facts["settlement_additions_outside"], 4_200);
    let differs = sqlx::query(FACT_CHECK).fetch_all(&mut *tx).await.unwrap();
    assert!(differs.is_empty(), "the facts are those of the record");
}

/// The compensation of the contract is typed on the exit lines: the law's amount stays beside it, and the history has both.
#[tokio::test]
async fn the_typed_compensation_is_in_the_history() {
    let w = world().await;
    let hr = caller(&w.hr);
    let worker = employee(&w, "S703", "INDEFINITE").await;
    let draft = settle(&w, worker, TerminationType::Art77Unlawful).await;
    let by_law = draft.compensation;
    assert_eq!(draft.compensation_calculated, Some(by_law));
    for typed in [Some(1_000_000), Some(1_000_000), None] {
        let after = settlements::resolve_exit_lines_of(
            &w.eos,
            &hr,
            &meta(),
            draft.id,
            &said(false, false, typed),
        )
        .await
        .unwrap();
        assert_eq!(after.compensation_calculated, Some(by_law));
    }
    let history = amounts::history(&w.eos, &hr, draft.id).await.unwrap().items;
    let rows: Vec<(Money, bool)> = history
        .iter()
        .map(|row| (row.amount, row.is_calculated))
        .collect();
    assert_eq!(
        rows,
        [(by_law, true), (sar(1_000_000), false), (by_law, true)]
    );
}

/// Nobody makes, changes, sends or cancels his own settlement; the account owner may, and still does not approve it himself.
#[tokio::test]
async fn nobody_handles_his_own_settlement_but_the_owner() {
    let w = world().await;
    let (hr, owner) = (caller(&w.hr), caller(&w.owner));
    let himself = employee(&w, "S704", "INDEFINITE").await;
    became_employee(&w, himself, &w.hr).await;
    let input = SettlementInput {
        employee_id: himself,
        termination_type: TerminationType::ContractEnd,
        last_working_day: day(2026, 12, 10),
        note: None,
    };
    let error = settlements::create(&w.eos, &hr, &meta(), &input)
        .await
        .unwrap_err();
    refused(
        &error,
        ErrorCode::ValidationFailed,
        "employee_id",
        "OWN_SETTLEMENT",
    );
    let his = settlements::create(&w.eos, &owner, &meta(), &input)
        .await
        .unwrap();
    let bonus = entry(&w, his.id, EntryKind::Addition, 1_000).await;
    let more = set(
        SettlementAmountPart::Award,
        Some(his.award_calculated.halalas() + 1),
        his.award_calculated,
    );
    let remark = SettlementRemarkInput {
        body: "synthetic".to_owned(),
        idempotency_key: Uuid::now_v7(),
    };
    let none = RecalculateInput::default();
    // What the owner put there, he may neither change nor take away.
    let theirs = amounts::add_entry(&w.eos, &owner, &meta(), his.id, &bonus)
        .await
        .unwrap();
    let said_of_him = remarks::add(&w.eos, &owner, &meta(), his.id, &remark)
        .await
        .unwrap();
    let on_entry = (his.id, theirs.entries[0].id);
    let on_remark = (his.id, said_of_him.remarks[0].id);
    let other_amount = SettlementEntryUpdate {
        amount: sar(2_000),
        note: None,
        payment_way: None,
        expected_version: 1,
    };
    let other_text = SettlementRemarkUpdate {
        body: "synthetic too".to_owned(),
        expected_version: 1,
    };
    let custody = SettlementCustodyInput {
        charges: Vec::new(),
        override_reason: Some("synthetic waiver of nothing".to_owned()),
    };
    for (files, id) in [
        (PartFiles::Entry, on_entry.1),
        (PartFiles::Remark, on_remark.1),
    ] {
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        files
            .authorize(&mut tx, &hr, id, FileAction::Open)
            .await
            .unwrap();
        let error = files.authorize(&mut tx, &hr, id, FileAction::Attach).await;
        refused(
            &error.unwrap_err(),
            ErrorCode::ValidationFailed,
            "settlement_id",
            "OWN_SETTLEMENT",
        );
    }
    for error in [
        amounts::change_entry(&w.eos, &hr, &meta(), on_entry, &other_amount).await,
        amounts::delete_entry(&w.eos, &hr, &meta(), on_entry, 1).await,
        remarks::change(&w.eos, &hr, &meta(), on_remark, &other_text).await,
        remarks::delete(&w.eos, &hr, &meta(), on_remark, 1).await,
        settlements::resolve_custody_of(&w.eos, &hr, &meta(), his.id, &custody).await,
        amounts::add_entry(&w.eos, &hr, &meta(), his.id, &bonus).await,
        amounts::set_amount(&w.eos, &hr, &meta(), his.id, &more).await,
        remarks::add(&w.eos, &hr, &meta(), his.id, &remark).await,
        settlements::recalculate(&w.eos, &hr, &meta(), his.id, &none).await,
        settlements::resolve_exit_lines_of(&w.eos, &hr, &meta(), his.id, &said(false, false, None))
            .await,
        settlements::submit(&w.eos, &hr, &meta(), his.id).await,
        settlements::cancel(&w.eos, &hr, &meta(), his.id).await,
    ] {
        refused(
            &error.unwrap_err(),
            ErrorCode::ValidationFailed,
            "settlement_id",
            "OWN_SETTLEMENT",
        );
    }

    let owners = employee(&w, "S705", "INDEFINITE").await;
    became_employee(&w, owners, &w.owner).await;
    let input = SettlementInput {
        employee_id: owners,
        ..input
    };
    let own = settlements::create(&w.eos, &owner, &meta(), &input)
        .await
        .unwrap();
    let more = set(
        SettlementAmountPart::Award,
        Some(own.award_calculated.halalas() + 1),
        own.award_calculated,
    );
    let edited = amounts::set_amount(&w.eos, &owner, &meta(), own.id, &more)
        .await
        .unwrap();
    assert_eq!(
        edited.award_edit.unwrap().edited_by.unwrap().employee_code,
        "S705"
    );
}

/// Remarks move no amount; the files of a remark and of an entry follow the rights and the state of the settlement.
#[tokio::test]
async fn remarks_and_files_follow_the_settlement() {
    let w = world().await;
    let hr = caller(&w.hr);
    let worker = employee(&w, "S706", "INDEFINITE").await;
    let draft = settle(&w, worker, TerminationType::ContractEnd).await;
    let input = SettlementRemarkInput {
        body: " synthetic remark ".to_owned(),
        idempotency_key: Uuid::now_v7(),
    };
    for _ in 0..2 {
        let with = remarks::add(&w.eos, &hr, &meta(), draft.id, &input)
            .await
            .unwrap();
        assert_eq!(with.remarks.len(), 1);
        assert_eq!(with.remarks[0].body, "synthetic remark");
        assert_eq!(with.net_amount, draft.net_amount);
    }
    let bonus = entry(&w, draft.id, EntryKind::Addition, 1_000).await;
    let with = amounts::add_entry(&w.eos, &hr, &meta(), draft.id, &bonus)
        .await
        .unwrap();
    let (remark, added) = (with.remarks[0].id, with.entries[0].id);
    let may = |who: Principal, files: PartFiles, id: Uuid, action: FileAction| {
        let w = &w;
        async move {
            let who = caller(&who);
            let tenant = who.principal.tenant;
            let mut tx = w.db.app_user().begin_tenant(&tenant).await.unwrap();
            files.authorize(&mut tx, &who, id, action).await
        }
    };
    for (files, id) in [(PartFiles::Remark, remark), (PartFiles::Entry, added)] {
        for action in [FileAction::Open, FileAction::Attach] {
            may(w.hr, files, id, action).await.unwrap();
            let stranger = may(w.stranger, files, id, action).await;
            assert_eq!(stranger.unwrap_err().code, ErrorCode::NotFound);
            let unknown = may(w.hr, files, draft.id, action).await;
            assert_eq!(unknown.unwrap_err().code, ErrorCode::NotFound);
        }
    }
    settlements::submit(&w.eos, &hr, &meta(), draft.id)
        .await
        .unwrap();
    for (files, id) in [(PartFiles::Remark, remark), (PartFiles::Entry, added)] {
        may(w.hr, files, id, FileAction::Open).await.unwrap();
        let error = may(w.hr, files, id, FileAction::Attach).await.unwrap_err();
        refused(&error, ErrorCode::Conflict, "status", "NOT_DRAFT");
    }
    let error = remarks::delete(&w.eos, &hr, &meta(), (draft.id, remark), 1)
        .await
        .unwrap_err();
    refused(&error, ErrorCode::Conflict, "status", "NOT_DRAFT");
}

/// q1076-2: whoever set an amount, or added, changed or deleted an entry, approves the settlement neither as the approver of the path
/// nor in somebody's place, and the step is not given to him. Another one does, and the account owner whatever he did.
#[tokio::test]
async fn whoever_touched_the_amounts_does_not_approve_them() {
    let w = world().await;
    let hr = caller(&w.hr);
    let admin = || {
        member_with_role(
            w.db.migrator(),
            w.db.app_user(),
            w.tenant,
            DefaultRole::HrAdmin,
        )
    };
    let (edited, added, deleted, other) =
        (admin().await, admin().await, admin().await, admin().await);
    let worker = employee(&w, "S707", "INDEFINITE").await;
    let draft = settle(&w, worker, TerminationType::ContractEnd).await;
    let more = |by: i64| {
        let calculated = draft.award_calculated;
        set(
            SettlementAmountPart::Award,
            Some(calculated.halalas() + by),
            calculated,
        )
    };
    let first = amounts::set_amount(&w.eos, &caller(&edited), &meta(), draft.id, &more(100))
        .await
        .unwrap();
    let over = SettlementAmountInput {
        expected_edit_id: first.award_edit.map(|edit| edit.id),
        ..more(200)
    };
    // Somebody else's amount stands now: who set the first one had a hand in it all the same.
    amounts::set_amount(&w.eos, &caller(&w.owner), &meta(), draft.id, &over)
        .await
        .unwrap();
    let bonus = entry(&w, draft.id, EntryKind::Addition, 1_000).await;
    let with = amounts::add_entry(&w.eos, &caller(&added), &meta(), draft.id, &bonus)
        .await
        .unwrap();
    let id = with.entries[0].id;
    amounts::delete_entry(&w.eos, &caller(&deleted), &meta(), (draft.id, id), 1)
        .await
        .unwrap();
    let request = settlements::submit(&w.eos, &hr, &meta(), draft.id)
        .await
        .unwrap()
        .approval_request_id
        .unwrap();
    let engine = &w.eos.approvals;
    let activation = || async {
        let seen = approvals::requests::get(engine, &caller(&w.owner), request).await;
        seen.unwrap().request.activation
    };
    let prepared = |error: AppError| {
        refused(
            &error,
            ErrorCode::Conflict,
            "member",
            "PREPARED_THE_SETTLEMENT",
        );
    };
    let reason = "synthetic: the owner is travelling";
    // In the owner's place, and the step given to him.
    for maker in [&edited, &added, &deleted] {
        let input = DecideForInput {
            decision: Decision::Approve,
            activation: activation().await,
            reason: reason.to_owned(),
        };
        let error = decide_for(engine, &caller(maker), &meta(), request, &input).await;
        prepared(error.unwrap_err());
        let input = HandOverInput {
            to_membership_id: maker.membership_id,
            activation: activation().await,
            reason: reason.to_owned(),
        };
        let error = hand_over(engine, &caller(&other), &meta(), request, &input).await;
        prepared(error.unwrap_err());
    }
    // The account owner set an amount too, and is still the approver when there is nobody else.
    let approve = |activation| DecisionInput {
        decision: Decision::Approve,
        activation,
        comment: None,
    };
    let input = approve(activation().await);
    approvals::requests::decide(engine, &caller(&w.owner), &meta(), request, &input)
        .await
        .unwrap();

    // The company lets its HR admins approve: the one who set the amount is not the one who approves it.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let moved = sqlx::query(
        "UPDATE approval_chains SET steps = replace(steps::text, '\"owner\"', '\"hr_admin\"')::jsonb, version = version + 1 \
         WHERE request_type_id = (SELECT request_type_id FROM approval_requests WHERE id = $1) \
           AND steps::text LIKE '%\"owner\"%'",
    )
    .bind(request)
    .execute(&mut *tx)
    .await
    .unwrap();
    assert_eq!(moved.rows_affected(), 1);
    tx.commit().await.unwrap();
    let worker = employee(&w, "S708", "INDEFINITE").await;
    let second = settle(&w, worker, TerminationType::ContractEnd).await;
    let more = set(
        SettlementAmountPart::Award,
        Some(second.award_calculated.halalas() + 1),
        second.award_calculated,
    );
    amounts::set_amount(&w.eos, &caller(&edited), &meta(), second.id, &more)
        .await
        .unwrap();
    let request = settlements::submit(&w.eos, &hr, &meta(), second.id)
        .await
        .unwrap()
        .approval_request_id
        .unwrap();
    let seen = approvals::requests::get(engine, &caller(&other), request)
        .await
        .unwrap();
    assert!(seen.can_decide && seen.can_approve && seen.request.approve_refusal.is_none());
    // q1092-3: who had a hand in it reads why before he presses, in the request and in the list of what waits for him.
    let his = approvals::requests::get(engine, &caller(&edited), request)
        .await
        .unwrap();
    assert!(his.can_decide && his.can_return && !his.can_approve);
    let why = his.request.approve_refusal.unwrap();
    assert_eq!(
        (why.field.as_str(), why.code.as_str(), why.next),
        (
            "member",
            "PREPARED_THE_SETTLEMENT",
            ApproveNext::AnotherApprover
        )
    );
    assert_eq!(refusal_in_list(&w, &edited, request).await, Some(why));
    assert_eq!(refusal_in_list(&w, &other, request).await, None);
    // The reminder goes to those who can approve it.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let told = approvals::remind::who_decides(engine, &mut tx, request)
        .await
        .unwrap();
    drop(tx);
    assert!(told.contains(&other.membership_id) && !told.contains(&edited.membership_id));
    let input = approve(seen.request.activation);
    let error = approvals::requests::decide(engine, &caller(&edited), &meta(), request, &input)
        .await
        .unwrap_err();
    prepared(error);
    let read = settlements::get(&w.eos, &hr, second.id).await.unwrap();
    assert!(!warned(&read, "NO_FREE_APPROVER"), "others of the role may");
    approvals::requests::decide(engine, &caller(&other), &meta(), request, &input)
        .await
        .unwrap();

    // Everybody of the role had a hand in it: the sending says so, and the step still goes on both ways.
    let admins = [&w.hr, &edited, &added, &deleted, &other];
    for (code, by_owner) in [("S710", true), ("S711", false)] {
        let worker = employee(&w, code, "INDEFINITE").await;
        let third = settle(&w, worker, TerminationType::ContractEnd).await;
        for admin in admins {
            let bonus = entry(&w, third.id, EntryKind::Addition, 1_000).await;
            amounts::add_entry(&w.eos, &caller(admin), &meta(), third.id, &bonus)
                .await
                .unwrap();
        }
        let sent = settlements::submit(&w.eos, &hr, &meta(), third.id)
            .await
            .unwrap();
        assert!(warned(&sent, "NO_FREE_APPROVER"));
        let request = sent.approval_request_id.unwrap();
        let why = refusal_in_list(&w, &edited, request).await.unwrap();
        assert_eq!(why.next, ApproveNext::HandOver);
        // Nobody of them can: all of them are reminded, so the request is never without anybody.
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        let told = approvals::remind::who_decides(engine, &mut tx, request)
            .await
            .unwrap();
        drop(tx);
        assert!(told.contains(&edited.membership_id) && told.contains(&other.membership_id));
        let owner = caller(&w.owner);
        let seen = approvals::requests::get(engine, &owner, request)
            .await
            .unwrap();
        let activation = seen.request.activation;
        let error = approvals::requests::decide(
            engine,
            &caller(&edited),
            &meta(),
            request,
            &approve(activation),
        )
        .await
        .unwrap_err();
        prepared(error);
        if by_owner {
            let input = DecideForInput {
                decision: Decision::Approve,
                activation,
                reason: reason.to_owned(),
            };
            decide_for(engine, &owner, &meta(), request, &input)
                .await
                .unwrap();
        } else {
            let input = HandOverInput {
                to_membership_id: w.officer.membership_id,
                activation,
                reason: reason.to_owned(),
            };
            hand_over(engine, &owner, &meta(), request, &input)
                .await
                .unwrap();
            let read = settlements::get(&w.eos, &hr, third.id).await.unwrap();
            assert!(!warned(&read, "NO_FREE_APPROVER"));
            let seen = approvals::requests::get(engine, &owner, request)
                .await
                .unwrap();
            let input = approve(seen.request.activation);
            approvals::requests::decide(engine, &caller(&w.officer), &meta(), request, &input)
                .await
                .unwrap();
        }
    }
}

/// q1076-3: an addition that is also a monthly amount of his stands twice while the run of a month he worked in is open. It is said
/// when the settlement is read, whenever the run was made or locked.
#[tokio::test]
async fn an_addition_that_is_also_paid_monthly_is_said_while_a_run_is_open() {
    let w = world().await;
    let hr = caller(&w.hr);
    let worker = employee(&w, "S709", "INDEFINITE").await;
    let draft = settle(&w, worker, TerminationType::ContractEnd).await;
    let bonus = entry(&w, draft.id, EntryKind::Addition, 1_000).await;
    let with = amounts::add_entry(&w.eos, &hr, &meta(), draft.id, &bonus)
        .await
        .unwrap();
    assert!(!warned(&with, "ENTRY_IN_OPEN_RUN"));
    let t = *w.tenant.tenant_id.as_uuid();
    let said = || async {
        let read = settlements::get(&w.eos, &hr, draft.id).await.unwrap();
        warned(&read, "ENTRY_IN_OPEN_RUN")
    };
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO payroll_pay_components (tenant_id, employee_id, code, name_ar, name_en, amount, effective_from) \
         VALUES ($1, $2, $3, 'بدل تجريبي', 'Synthetic', 5000, DATE '2026-01-01')",
    )
    .bind(t)
    .bind(worker)
    .bind(&bonus.code)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert!(!said().await, "no run is open");
    // January: he has left by then.
    for (month, expected) in [("2027-01-01", false), ("2026-12-01", true)] {
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        sqlx::query(
            "INSERT INTO payroll_runs (tenant_id, legal_entity_id, period_start, period_end, created_by_membership_id) \
             SELECT $1, $2, m.d, (m.d + interval '1 month - 1 day')::date, $4 FROM (SELECT $3::date AS d) m",
        )
        .bind(t)
        .bind(w.entity)
        .bind(month)
        .bind(w.hr.membership_id)
        .execute(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(said().await, expected, "{month}");
    }
}
