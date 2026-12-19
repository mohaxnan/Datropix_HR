//! The exact share of a wage in the facts of a request is shown only to the person the request is about and to a
//! reader with `payroll.run.read` covering him; every other reader, whatever his step, keeps the band
//! (T-0233b, Owner 2026-12-19). What the facts store does not change: conditions still compare the exact share.

use access::{Caller, Grants, Target};
use db::TenantTx;
use kernel::AppError;
use serde_json::{Value, json};

use crate::Approvals;
use crate::money::{PAYROLL_READ, ShareBand, share_fact};
use crate::requests::ApprovalRequest;

/// The limit of the law (Art. 92(1)), for a request sent before its band was stored with it.
const LEGAL_LIMIT_BP: i64 = 1_000;

/// Leaves the exact share out of each of `views` the caller may not see it in; the band stays (or is added for
/// an older request).
pub(crate) async fn band(
    engine: &Approvals,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    views: &mut [ApprovalRequest],
) -> Result<(), AppError> {
    let mut payroll: Option<Grants> = None;
    for view in views.iter_mut() {
        let Some((exact, banded)) = share_fact(&view.request_type_code) else {
            continue;
        };
        let Some(share) = view.facts.get(exact).and_then(Value::as_i64) else {
            continue;
        };
        if let Value::Object(facts) = &mut view.facts {
            facts
                .entry(banded)
                .or_insert_with(|| json!(ShareBand::of(share, LEGAL_LIMIT_BP).code()));
        }
        let subject = engine.org.subject(tx, view.subject_ref).await?;
        if subject.as_ref().and_then(|s| s.membership_id) == Some(caller.principal.membership_id) {
            continue;
        }
        let grants = match &payroll {
            Some(grants) => grants,
            None => payroll.insert(
                caller
                    .access
                    .grants(tx, &caller.principal, PAYROLL_READ)
                    .await?,
            ),
        };
        let sees = subject.is_some_and(|s| grants.covers(&caller.principal, &Target::Subject(s)));
        if !sees && let Value::Object(facts) = &mut view.facts {
            facts.remove(exact);
        }
    }
    Ok(())
}
