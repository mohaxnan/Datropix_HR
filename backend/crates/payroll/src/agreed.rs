//! An approver approves the amount he saw (q1151-2). What a business trip or a ticket request pays is worked out again at each reading
//! until it is approved, so a policy, a cost or an amount typed by HR can change between the page the approver has open and his decision.
//!
//! - The decision says which amount he saw. When it approves the request and the amount is another one by now: 409 `seen_amount`
//!   [`AMOUNT_CHANGED`], and he looks again. Saying none means that he saw a request without an amount.
//! - What he saw is written down in the same transaction (`agreed`, migration 0180), and the job that applies the approval takes that. So
//!   nothing that changes between the two changes what is paid.
//! - An approval by the system sees nothing: the job works the amount out.
//!
//! Lock order: the approval request, then the trip or the ticket request.

use approvals::{ApprovalGiven, GuardFuture, LastApproval};
use kernel::{AppError, Money};

use crate::{conflict, tickets, trips};

/// 409 `seen_amount`: another amount than the one the approver saw.
pub const AMOUNT_CHANGED: &str = "AMOUNT_CHANGED";

/// The amount the approver saw; `None` = none. Made by the api for one decision ([`approvals::Approvals::with_last_approval`]).
#[derive(Debug, Clone, Copy)]
pub struct SeenAmount(pub Option<Money>);

impl LastApproval for SeenAmount {
    fn given<'a>(
        &'a self,
        tx: &'a mut db::TenantTx,
        approval: ApprovalGiven<'a>,
    ) -> GuardFuture<'a> {
        Box::pin(async move {
            let Some(id) = approval.entity_ref else {
                return Ok(());
            };
            let seen = self.0.map(Money::halalas);
            match approval.request_type_code {
                trips::APPROVAL_TYPE_CODE => trips::agree(tx, id, approval.decider, seen).await,
                tickets::APPROVAL_TYPE_CODE => tickets::agree(tx, id, seen).await,
                _ => Ok(()),
            }
        })
    }
}

/// The amount is the one he saw.
pub(crate) fn as_seen(now: Option<i64>, seen: Option<i64>) -> Result<(), AppError> {
    if now == seen {
        return Ok(());
    }
    Err(conflict(
        if seen.is_none() {
            "This request has an amount, and you approve only an amount you saw. Open the request and approve it there. If you may not see \
             the amount, leave the approval to somebody who does."
        } else {
            "The amount is not the one you saw. Look at the request again and approve it then."
        },
        "seen_amount",
        AMOUNT_CHANGED,
    ))
}
