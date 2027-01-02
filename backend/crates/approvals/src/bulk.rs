//! One decision on several waiting requests (T-0298, T-0116 w113b-3). Each request goes through [`crate::requests::decide`]'s own
//! checks in its own transaction, so one that is refused holds up no other, and the answer says per request what happened.
//!
//! What carries money is never decided here, neither approved nor rejected (T-0160): somebody opens it and sees the amount.

use std::collections::{HashMap, HashSet};

use access::Caller;
use audit::RequestMeta;
use db::TenantTx;
use kernel::{AppError, ErrorCode};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::engine::RequestRow;
use crate::form::FieldType;
use crate::requests::{Decision, DecisionInput, RequestStatus};
use crate::stand_in::refused;
use crate::{Approvals, field_error};

/// The most requests one call decides.
pub const MAX_REQUESTS: usize = 50;

/// What is decided on every chosen request. Sending back is not offered: each request needs its own words for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum BulkDecision {
    Approve,
    Reject,
}

/// One chosen request, as the list shows it.
#[derive(Debug, Clone, Copy, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct BulkDecisionRequest {
    pub request_id: Uuid,
    /// The request's `activation` the decider saw; a different current value: CHANGED.
    pub activation: i32,
}

#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct BulkDecisionInput {
    pub decision: BulkDecision,
    /// 1 to 50 requests, each one once.
    #[cfg_attr(feature = "openapi", schema(min_items = 1, max_items = 50))]
    pub requests: Vec<BulkDecisionRequest>,
    /// Written on every request. Up to 2000 characters.
    pub comment: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum BulkOutcome {
    Decided,
    NotDecided,
}

/// What happened to one chosen request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct BulkDecisionItem {
    pub request_id: Uuid,
    pub outcome: BulkOutcome,
    /// Its state after the decision: IN_APPROVAL when a further step waits. Null when it was not decided.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub status: Option<RequestStatus>,
    /// Why it was not decided; null when it was.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub code: Option<String>,
    /// In English, for whoever does not know `code`.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct BulkDecisionResult {
    /// How many of `items` were decided.
    pub decided: i32,
    /// In the order asked.
    pub items: Vec<BulkDecisionItem>,
}

/// Why a request is not decided together with others. CARRIES_MONEY: its type moves money or names an amount, or its form asks for
/// one. DECIDED_ALONE: it opens the pay of a month or ends an employment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum BulkRefusal {
    CarriesMoney,
    DecidedAlone,
}

impl BulkRefusal {
    /// What the type alone says.
    fn of_type(code: &str, module: Option<&str>) -> Option<Self> {
        if crate::money::is_money_type(code, module) || crate::money::pay_facts(code).is_some() {
            Some(BulkRefusal::CarriesMoney)
        } else if crate::money::needs_person(code, module) {
            Some(BulkRefusal::DecidedAlone)
        } else {
            None
        }
    }

    pub(crate) fn as_error(self) -> AppError {
        let (code, message) = match self {
            BulkRefusal::CarriesMoney => (
                "CARRIES_MONEY",
                "This request carries money. Open it to decide it.",
            ),
            BulkRefusal::DecidedAlone => (
                "DECIDED_ALONE",
                "This request is decided on its own. Open it to decide it.",
            ),
        };
        refused("request_id", code, message)
    }
}

/// Says for request after request whether it may be decided with others. Reads each form once.
#[derive(Debug, Default)]
pub(crate) struct Alone {
    asks_amount: HashMap<(Uuid, i32), bool>,
}

impl Alone {
    pub(crate) async fn refusal(
        &mut self,
        tx: &mut TenantTx,
        request: &RequestRow,
    ) -> Result<Option<BulkRefusal>, AppError> {
        let of_type = BulkRefusal::of_type(&request.type_code, request.module.as_deref());
        let (None, Some(version)) = (of_type, request.form_version) else {
            return Ok(of_type);
        };
        let key = (request.request_type_id, version);
        let asks = if let Some(asks) = self.asks_amount.get(&key) {
            *asks
        } else {
            let fields = crate::designer::fields_of(tx, key.0, version).await?;
            let asks = fields
                .iter()
                .any(|field| field.field_type == FieldType::Amount);
            self.asks_amount.insert(key, asks);
            asks
        };
        Ok(asks.then_some(BulkRefusal::CarriesMoney))
    }
}

/// Decides `input.requests` one after the other. 400 `requests` REQUIRED, TOO_MANY, DUPLICATE and `comment` TOO_LONG before anything
/// is decided; everything about one request stands in its own row of the answer.
pub async fn decide(
    engine: &Approvals,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &BulkDecisionInput,
) -> Result<BulkDecisionResult, AppError> {
    check_requests(&input.requests)?;
    crate::requests::comment_of(input.comment.as_deref())?;
    let mut tx = engine
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    crate::require_module_access(&mut tx, caller).await?;
    tx.commit().await?;
    let decision = match input.decision {
        BulkDecision::Approve => Decision::Approve,
        BulkDecision::Reject => Decision::Reject,
    };
    let mut items = Vec::with_capacity(input.requests.len());
    for chosen in &input.requests {
        let one = DecisionInput {
            decision,
            activation: chosen.activation,
            comment: input.comment.clone(),
        };
        let id = chosen.request_id;
        let done = crate::requests::decide_one(engine, caller, meta, id, &one, true).await;
        items.push(match done {
            Ok(request) => BulkDecisionItem {
                request_id: id,
                outcome: BulkOutcome::Decided,
                status: Some(request.status),
                code: None,
                message: None,
            },
            Err(error) => not_decided(id, error),
        });
    }
    let decided = items
        .iter()
        .filter(|item| item.outcome == BulkOutcome::Decided)
        .count();
    Ok(BulkDecisionResult {
        decided: i32::try_from(decided).unwrap_or(i32::MAX),
        items,
    })
}

fn check_requests(requests: &[BulkDecisionRequest]) -> Result<(), AppError> {
    let problem = |code| Err(AppError::validation(vec![field_error("requests", code)]));
    if requests.is_empty() {
        return problem("REQUIRED");
    }
    if requests.len() > MAX_REQUESTS {
        return problem("TOO_MANY");
    }
    let mut seen = HashSet::new();
    if !requests.iter().all(|one| seen.insert(one.request_id)) {
        return problem("DUPLICATE");
    }
    Ok(())
}

/// A request that is unknown, another approver's or decided meanwhile gets one and the same answer, so it tells of no request that is
/// not the caller's.
fn not_decided(request_id: Uuid, error: AppError) -> BulkDecisionItem {
    let (code, message) = match (error.code, error.details.into_iter().next()) {
        (_, Some(detail)) => (detail.code, error.message),
        (ErrorCode::NotFound | ErrorCode::Forbidden, None) => (
            "NOT_WAITING_FOR_YOU".to_owned(),
            "This request does not wait for your decision.".to_owned(),
        ),
        (ErrorCode::Internal | ErrorCode::ServiceUnavailable, None) => {
            ("FAILED".to_owned(), error.message)
        }
        (_, None) => ("REFUSED".to_owned(), error.message),
    };
    BulkDecisionItem {
        request_id,
        outcome: BulkOutcome::NotDecided,
        status: None,
        code: Some(code),
        message: Some(message),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_moves_money_or_names_an_amount_is_not_decided_with_others() {
        for kind in crate::kinds::REQUEST_KINDS {
            let refusal = BulkRefusal::of_type(kind.code, Some(kind.module));
            let money = kind.money || kind.pay_facts.is_some();
            assert_eq!(
                refusal == Some(BulkRefusal::CarriesMoney),
                money,
                "{}",
                kind.code
            );
            assert_eq!(
                refusal.is_some(),
                money || kind.needs_person,
                "{}",
                kind.code
            );
        }
        for code in ["leave", "attendance_correction", "req_0001"] {
            assert_eq!(BulkRefusal::of_type(code, None), None, "{code}");
        }
        let other = BulkRefusal::of_type("company_x", Some("loans"));
        assert_eq!(other, Some(BulkRefusal::CarriesMoney));
    }

    #[test]
    fn a_list_names_each_request_once_and_not_too_many() {
        let one = |_| BulkDecisionRequest {
            request_id: Uuid::now_v7(),
            activation: 1,
        };
        let code = |requests: &[BulkDecisionRequest]| {
            check_requests(requests)
                .err()
                .map(|error| error.details[0].code.clone())
        };
        let full: Vec<_> = (0..MAX_REQUESTS).map(one).collect();
        assert_eq!(code(&full), None);
        assert_eq!(code(&[]).as_deref(), Some("REQUIRED"));
        let more: Vec<_> = (0..=MAX_REQUESTS).map(one).collect();
        assert_eq!(code(&more).as_deref(), Some("TOO_MANY"));
        assert_eq!(code(&[full[0], full[0]]).as_deref(), Some("DUPLICATE"));
    }
}
