//! The employee answers for himself when a loan needs his consent ([`crate::consent`]) and has none: a loan
//! HR requested for him, or one that already runs (T-0228, migration 0061).
//!
//! - He answers once, yes or no, from his own account; nobody can do it for him, whatever his role.
//! - He sends back the figures he saw. When they are no longer true he is refused (STALE) and looks again.
//! - His yes holds while the loan takes no more than he saw, alone and together with his earlier loans.
//!   His no holds while it takes no less. Any other figures are a new question ([`crate::consent`]).
//! - HR can ask him ([`ask`]), which sends him a notice and changes nothing.

use access::Caller;
use alerts::{EntityType, Notice, NotificationKind, NotificationParams};
use approvals::money::ShareBand;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, Money, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::consent::{self, LoanConsentCheck, LoanConsentState};
use crate::loans::{Loan, LoanKind, format_month, load, lock, lock_employee, parse_month};
use crate::types::LoanTypeRef;
use crate::{
    LOAN_READ, LOAN_REQUEST, LOAN_REQUEST_ON_BEHALF, Loans, conflict, notices, query_failed,
    require_on_employee,
};

pub const LOAN_CONSENT_ANSWERED: Action = Action::new("loans.loan.consent_answer");
pub const LOAN_CONSENT_ASKED: Action = Action::new("loans.loan.consent_ask");
/// Answers one loan may ever have (migration 0061 CHECK on `seq`).
const MAX_ANSWERS: usize = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LoanConsentAnswerKind {
    Agreed,
    Refused,
}

impl LoanConsentAnswerKind {
    const fn db_value(self) -> &'static str {
        match self {
            LoanConsentAnswerKind::Agreed => "AGREED",
            LoanConsentAnswerKind::Refused => "REFUSED",
        }
    }

    pub(crate) fn from_db(value: &str) -> Option<Self> {
        match value {
            "AGREED" => Some(LoanConsentAnswerKind::Agreed),
            "REFUSED" => Some(LoanConsentAnswerKind::Refused),
            _ => None,
        }
    }
}

/// What one loan takes in the month of the question.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LoanConsentPart {
    pub loan_id: Uuid,
    pub kind: LoanKind,
    /// The company's type, by the names it had when this was read; an answer from before T-0279 S4 has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loan_type: Option<LoanTypeRef>,
    pub amount: Money,
}

/// What the employee is asked to agree to. The wage, the sum and his other loans' amounts only for the employee
/// himself and a reader with `payroll.run.read` on him; for everybody else (his manager too) they are null / left
/// out, and the share, the limit and `other_loans` stay (T-0233).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LoanConsentFigures {
    /// The amount of the loan.
    pub principal: Money,
    /// Its largest open installment.
    pub installment: Money,
    /// `YYYY-MM`: the month in which his running loans take the most.
    pub month: String,
    /// What they take in that month, this loan included: the sum of `loans`. Null when hidden.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub together: Option<Money>,
    /// Null when hidden.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub monthly_wage: Option<Money>,
    /// `together` in basis points of `monthly_wage`. Null when hidden (T-0233b: then only `share_band`).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub share_bp: Option<i64>,
    /// The band of the share against `limit_bp`.
    pub share_band: ShareBand,
    pub limit_bp: i64,
    /// How many of his other running loans have an installment in that month.
    pub other_loans: i32,
    /// Every running loan of his with an installment in that month, this one included; only this one when
    /// hidden.
    pub loans: Vec<LoanConsentPart>,
}

impl LoanConsentFigures {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        principal: Money,
        installment: Money,
        month: String,
        together: Money,
        monthly_wage: Money,
        share_bp: i64,
        limit_bp: i64,
        loans: Vec<LoanConsentPart>,
    ) -> Self {
        let other_loans = i32::try_from(loans.len().saturating_sub(1)).unwrap_or(i32::MAX);
        Self {
            principal,
            installment,
            month,
            together: Some(together),
            monthly_wage: Some(monthly_wage),
            share_bp: Some(share_bp),
            share_band: ShareBand::of(share_bp, limit_bp),
            limit_bp,
            other_loans,
            loans,
        }
    }

    /// For a reader who may not see his money ([`consent::PayView`]): his own loan's part stays.
    fn hide_pay(&mut self, loan: Uuid) {
        self.together = None;
        self.monthly_wage = None;
        self.share_bp = None;
        self.loans.retain(|part| part.loan_id == loan);
    }
}

/// An answer the employee gave, with the figures he saw.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LoanConsentAnswer {
    pub answer: LoanConsentAnswerKind,
    pub answered_at: Timestamp,
    pub figures: LoanConsentFigures,
}

/// The question of one loan and the answers so far.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LoanConsentQuestion {
    pub loan_id: Uuid,
    /// As on the loan; null for a loan that is closed or has no open installment.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub check: Option<LoanConsentCheck>,
    /// His consent is missing and the reader is the employee: he can answer now.
    pub can_answer: bool,
    /// What he would agree to; null without a contract wage or an open installment.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub figures: Option<LoanConsentFigures>,
    /// His answers, the last one first. One that no longer counts (the figures changed) stays here.
    pub answers: Vec<LoanConsentAnswer>,
}

/// The employee's answer, with the figures he saw (`figures` of the question).
#[derive(Debug, Clone, Copy, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct LoanConsentInput {
    pub answer: LoanConsentAnswerKind,
    pub installment: Money,
    pub together: Money,
    pub share_bp: i64,
}

/// Needs `loans.loan.read` on the employee, or to be a decider of the loan's approval request (any step
/// kind: the request designer sets them). 403 without either anywhere; 404 unknown loan and one out of
/// the reader's reach (s547-2: an id out of reach is not told to exist). What figures he sees depends only
/// on his own rights ([`consent::PayView`]), never on the kind of step he holds (T-0233).
pub async fn question(
    module: &Loans,
    caller: &Caller<'_>,
    loan_id: Uuid,
) -> Result<LoanConsentQuestion, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let found = load(&mut tx, loan_id).await?;
    let decider = match found.as_ref().and_then(|loan| loan.approval_request_id) {
        Some(request) => {
            approvals::requests::is_decider(&module.approvals, &mut tx, &caller.principal, request)
                .await?
        }
        None => false,
    };
    if !decider {
        caller.grants(&mut tx, LOAN_READ).await?;
    }
    let loan = found.ok_or_else(AppError::not_found)?;
    if !decider {
        require_read_or_404(&mut tx, caller, loan.employee_id).await?;
    }
    let question = question_of(&mut tx, module, caller, &loan).await?;
    tx.commit().await?;
    Ok(question)
}

/// `loans.loan.read` on the employee of a loan whose id the caller sent: 404 out of reach, as for an
/// unknown loan. The caller holds the permission somewhere (checked first).
async fn require_read_or_404(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    employee: Uuid,
) -> Result<(), AppError> {
    match require_on_employee(tx, caller, LOAN_READ, employee).await {
        Ok(_) => Ok(()),
        Err(error) if error.code == kernel::ErrorCode::Forbidden => Err(AppError::not_found()),
        Err(error) => Err(error),
    }
}

async fn is_own(tx: &mut TenantTx, caller: &Caller<'_>, loan: &Loan) -> Result<bool, AppError> {
    let own = people::directory::employee_of_membership(tx, caller.principal.membership_id).await?;
    Ok(own == Some(loan.employee_id))
}

async fn question_of(
    tx: &mut TenantTx,
    module: &Loans,
    caller: &Caller<'_>,
    loan: &Loan,
) -> Result<LoanConsentQuestion, AppError> {
    let open = consent::read(tx, &[loan.employee_id], module.today()).await?;
    let mut check = open.check(loan.employee_id, loan.id);
    let missing = check
        .as_ref()
        .is_some_and(|check| check.state == LoanConsentState::Missing);
    let mut figures = open.figures(loan.employee_id, loan.id, loan.principal);
    let mut answers = answers_of(tx, loan.id).await?;
    let sees = consent::PayView::of(tx, caller)
        .await?
        .sees(tx, caller, loan.employee_id)
        .await?;
    if !sees {
        if let Some(check) = check.as_mut() {
            check.hide_pay();
        }
        if let Some(figures) = figures.as_mut() {
            figures.hide_pay(loan.id);
        }
        for answer in &mut answers {
            answer.figures.hide_pay(loan.id);
        }
    }
    Ok(LoanConsentQuestion {
        loan_id: loan.id,
        figures,
        can_answer: missing && is_own(tx, caller, loan).await?,
        check,
        answers,
    })
}

type AnswerRow = (
    String,
    DateTime<Utc>,
    i64,
    i64,
    NaiveDate,
    i64,
    i64,
    i64,
    i64,
    serde_json::Value,
);

async fn answers_of(tx: &mut TenantTx, loan: Uuid) -> Result<Vec<LoanConsentAnswer>, AppError> {
    let rows: Vec<AnswerRow> = sqlx::query_as(
        "SELECT answer, created_at, principal, installment, month, together, monthly_wage, share_bp, limit_bp, loans \
         FROM loan_consents WHERE tenant_id = $1 AND loan_id = $2 ORDER BY seq DESC",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(loan)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list loan consents"))?;
    rows.into_iter()
        .map(|row| {
            let (answer, at, principal, installment, month, together, wage, share, limit, loans) =
                row;
            Ok(LoanConsentAnswer {
                answer: LoanConsentAnswerKind::from_db(&answer).ok_or_else(AppError::internal)?,
                answered_at: Timestamp::from_datetime(at),
                figures: LoanConsentFigures::new(
                    Money::from_halalas(principal),
                    Money::from_halalas(installment),
                    format_month(month),
                    Money::from_halalas(together),
                    Money::from_halalas(wage),
                    share,
                    limit,
                    serde_json::from_value(loans).map_err(|_| AppError::internal())?,
                ),
            })
        })
        .collect()
}

/// The employee answers on his OWN loan (`loans.loan.request`). 404 unknown / out of read scope; 403 someone
/// else's loan; 409 `answer` NOT_ASKED (no consent is missing) / ALREADY_ANSWERED (the other answer stands) /
/// TOO_MANY (100 answers),
/// `together` STALE (the figures changed meanwhile). The same answer again changes nothing. Audited; whoever
/// requested the loan for him is told (LOAN_CONSENT_ANSWERED).
pub async fn answer(
    module: &Loans,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    loan_id: Uuid,
    input: &LoanConsentInput,
) -> Result<LoanConsentQuestion, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, LOAN_REQUEST).await?;
    let loan = lock(&mut tx, loan_id).await?;
    if !is_own(&mut tx, caller, &loan).await? {
        caller.grants(&mut tx, LOAN_READ).await?;
        require_read_or_404(&mut tx, caller, loan.employee_id).await?;
        return Err(access::AccessDenied.into());
    }
    // A request of his own at the same moment would change the figures.
    lock_employee(&mut tx, loan.employee_id).await?;
    let asked = question_of(&mut tx, module, caller, &loan).await?;
    if !asked.can_answer {
        let state = asked.check.as_ref().map(|check| check.state);
        let stands = asked.answers.first().is_some_and(|last| match last.answer {
            LoanConsentAnswerKind::Agreed => state == Some(LoanConsentState::Given),
            LoanConsentAnswerKind::Refused => state == Some(LoanConsentState::Refused),
        });
        if !stands {
            return Err(conflict(
                "This loan needs no answer from you.",
                "answer",
                "NOT_ASKED",
            ));
        }
        if asked.answers.first().map(|last| last.answer) == Some(input.answer) {
            tx.commit().await?;
            return Ok(asked);
        }
        return Err(conflict(
            "You have answered already, and the figures are the same.",
            "answer",
            "ALREADY_ANSWERED",
        ));
    }
    // His own loan: he sees every figure.
    let figures = asked.figures.ok_or_else(AppError::internal)?;
    let together = figures.together.ok_or_else(AppError::internal)?;
    let wage = figures.monthly_wage.ok_or_else(AppError::internal)?;
    let share = figures.share_bp.ok_or_else(AppError::internal)?;
    if (input.installment, input.together, input.share_bp) != (figures.installment, together, share)
    {
        return Err(conflict(
            "The figures of your loans changed meanwhile; look at them again.",
            "together",
            "STALE",
        ));
    }
    if asked.answers.len() >= MAX_ANSWERS {
        return Err(conflict(
            "This loan was answered too often: a signed paper is needed.",
            "answer",
            "TOO_MANY",
        ));
    }
    let seq = i32::try_from(asked.answers.len() + 1).map_err(|_| AppError::internal())?;
    sqlx::query(
        "INSERT INTO loan_consents (tenant_id, loan_id, seq, answer, principal, installment, month, together, \
         monthly_wage, share_bp, limit_bp, loans, answered_by_membership_id) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(loan_id)
    .bind(seq)
    .bind(input.answer.db_value())
    .bind(figures.principal.halalas())
    .bind(figures.installment.halalas())
    .bind(parse_month(&figures.month).ok_or_else(AppError::internal)?)
    .bind(together.halalas())
    .bind(wage.halalas())
    .bind(share)
    .bind(figures.limit_bp)
    .bind(serde_json::to_value(&figures.loans).map_err(|_| AppError::internal())?)
    .bind(caller.principal.membership_id)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("store loan consent"))?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: LOAN_CONSENT_ANSWERED,
            entity_type: "loan",
            entity_id: Some(loan_id),
            before: None,
            after: Some(json!({
                "answer": input.answer, "seq": seq, "installment": figures.installment,
                "together": together, "share_bp": share, "month": figures.month,
            })),
        },
    )
    .await?;
    tell_requester(&mut tx, caller, &loan, input.answer, seq).await?;
    let after = question_of(&mut tx, module, caller, &loan).await?;
    tx.commit().await?;
    Ok(after)
}

async fn tell_requester(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    loan: &Loan,
    answer: LoanConsentAnswerKind,
    seq: i32,
) -> Result<(), AppError> {
    let requester: Option<Uuid> = sqlx::query_scalar(
        "SELECT requested_by_membership_id FROM loans WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(loan.id)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("find the requester of a loan"))?;
    let Some(requester) = requester.filter(|one| *one != caller.principal.membership_id) else {
        return Ok(());
    };
    let notice = Notice::new(
        NotificationKind::LoanConsentAnswered,
        EntityType::Loan,
        loan.id,
    )
    .about(Some(loan.employee_id))
    .with(NotificationParams {
        decision: Some(answer.db_value().to_owned()),
        ..NotificationParams::default()
    })
    .once_per(seq.to_string());
    alerts::notify(tx, &notice, &[requester]).await?;
    Ok(())
}

/// HR asks the employee for his answer: a notice (LOAN_CONSENT_ASKED), at most one a day for a loan. Needs
/// `loans.loan.request_on_behalf` on the employee, never on one's own loan. 409 `answer` NOT_ASKED (no
/// consent is missing), `employee_id` NO_ACCOUNT (he has no user: he signs a paper). Audited.
pub async fn ask(
    module: &Loans,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    loan_id: Uuid,
) -> Result<LoanConsentQuestion, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, LOAN_REQUEST_ON_BEHALF).await?;
    let loan = lock(&mut tx, loan_id).await?;
    let employee =
        require_on_employee(&mut tx, caller, LOAN_REQUEST_ON_BEHALF, loan.employee_id).await?;
    crate::forbid_own_loan(&mut tx, caller, loan.employee_id).await?;
    let question = question_of(&mut tx, module, caller, &loan).await?;
    if question.check.as_ref().map(|check| check.state) != Some(LoanConsentState::Missing) {
        return Err(conflict(
            "No consent of the employee is missing on this loan.",
            "answer",
            "NOT_ASKED",
        ));
    }
    if employee.membership_id.is_none() {
        return Err(conflict(
            "This employee has no account: he signs a paper.",
            "employee_id",
            "NO_ACCOUNT",
        ));
    }
    tell_employee(&mut tx, module, &loan).await?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: LOAN_CONSENT_ASKED,
            entity_type: "loan",
            entity_id: Some(loan_id),
            before: None,
            after: None,
        },
    )
    .await?;
    tx.commit().await?;
    Ok(question)
}

/// The notice that his answer is needed, once a day for a loan.
pub(crate) async fn tell_employee(
    tx: &mut TenantTx,
    module: &Loans,
    loan: &Loan,
) -> Result<(), AppError> {
    notices::to_employee(
        tx,
        NotificationKind::LoanConsentAsked,
        loan.id,
        loan.employee_id,
        NotificationParams::default(),
        Some(module.today().to_string()),
    )
    .await
}
