//! What is added to a loan after its request was sent (T-0279 S3, migration 0142): more guarantors or more description.
//! Neither text changes once the request is sent, here and in the database. An addition is a row of its own: it says who added
//! it and when, and it is never changed or taken away. Both hold names of people, so neither the log nor the audit has them.

use std::collections::BTreeSet;

use access::Caller;
use audit::{Actor, RequestMeta};
use chrono::{DateTime, Utc};
use db::TenantTx;
use kernel::{AppError, EmployeeRef, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::lifecycle::{answer, audit_change};
use crate::loans::{LOAN_ADDED_TO, Loan, LoanStatus, lock, require_manage};
use crate::paper::LOAN_CLOSED;
use crate::{LOAN_MANAGE, Loans, conflict, field_error, query_failed};

/// Longest text of the guarantors, with the request and in one addition.
pub(crate) const MAX_TEXT: usize = 500;
/// Most additions of one loan.
const MAX_ADDITIONS: usize = 50;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LoanAdditionField {
    Guarantors,
    Description,
}

impl LoanAdditionField {
    const fn db_value(self) -> &'static str {
        match self {
            LoanAdditionField::Guarantors => "GUARANTORS",
            LoanAdditionField::Description => "DESCRIPTION",
        }
    }

    fn from_db(value: &str) -> Option<Self> {
        match value {
            "GUARANTORS" => Some(LoanAdditionField::Guarantors),
            "DESCRIPTION" => Some(LoanAdditionField::Description),
            _ => None,
        }
    }

    /// The field of [`LoanAdditionInput`].
    const fn input_name(self) -> &'static str {
        match self {
            LoanAdditionField::Guarantors => "guarantor_names",
            LoanAdditionField::Description => "note",
        }
    }
}

/// One text added to a loan after the request was sent. It is never changed or taken away.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LoanAddition {
    pub id: Uuid,
    pub field: LoanAdditionField,
    pub text: String,
    pub added_at: Timestamp,
    /// Left out in the employee's view of his own loan, and for a user without an employee record.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub added_by: Option<EmployeeRef>,
}

/// At least one of the two. Blank text counts as left out.
#[derive(Debug, Clone, Default, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct LoanAdditionInput {
    /// More names, separated by commas, up to 500 characters.
    pub guarantor_names: Option<String>,
    /// More description, up to 500 characters.
    pub note: Option<String>,
}

/// The texts of a valid input.
fn check(input: &LoanAdditionInput) -> Result<Vec<(LoanAdditionField, &str)>, AppError> {
    let given = [
        (LoanAdditionField::Guarantors, &input.guarantor_names),
        (LoanAdditionField::Description, &input.note),
    ];
    let texts: Vec<(LoanAdditionField, &str)> = given
        .into_iter()
        .filter_map(|(field, text)| text.as_deref().map(|text| (field, text.trim())))
        .filter(|(_, text)| !text.is_empty())
        .collect();
    if texts.is_empty() {
        return Err(AppError::validation(vec![field_error(
            "guarantor_names",
            "REQUIRED",
        )]));
    }
    let long: Vec<_> = texts
        .iter()
        .filter(|(_, text)| text.chars().count() > MAX_TEXT)
        .map(|(field, _)| field_error(field.input_name(), "TOO_LONG"))
        .collect();
    if long.is_empty() {
        Ok(texts)
    } else {
        Err(AppError::validation(long))
    }
}

/// Adds to the guarantors or the description of a loan that waits or is repaid. Needs `loans.loan.manage` on the employee, never
/// one's own loan. 400 TOO_LONG / REQUIRED; 409 `loan_id` LOAN_CLOSED, ALREADY_ADDED (the same text is there, so a second click
/// adds nothing), TOO_MANY. Audited: which fields, never the text.
pub async fn add(
    module: &Loans,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    loan_id: Uuid,
    input: &LoanAdditionInput,
) -> Result<Loan, AppError> {
    let texts = check(input)?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, LOAN_MANAGE).await?;
    let loan = lock(&mut tx, loan_id).await?;
    require_manage(&mut tx, caller, &loan).await?;
    if !matches!(loan.status, LoanStatus::Pending | LoanStatus::Active) {
        return Err(conflict(
            "A closed loan is no longer added to.",
            "loan_id",
            LOAN_CLOSED,
        ));
    }
    let there = rows_of(&mut tx, &[loan_id]).await?;
    for (field, text) in &texts {
        let sent = match field {
            LoanAdditionField::Guarantors => &loan.guarantor_names,
            LoanAdditionField::Description => &loan.note,
        };
        let added = there
            .iter()
            .any(|row| row.field == *field && row.text == *text);
        if added || sent.as_deref() == Some(*text) {
            return Err(conflict(
                "This text is already on the loan.",
                "loan_id",
                "ALREADY_ADDED",
            ));
        }
    }
    if there.len() + texts.len() > MAX_ADDITIONS {
        return Err(conflict(
            "Nothing more can be added to this loan.",
            "loan_id",
            "TOO_MANY",
        ));
    }
    for (field, text) in &texts {
        sqlx::query(
            "INSERT INTO loan_additions (tenant_id, loan_id, field, body, added_by_membership_id) \
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(loan_id)
        .bind(field.db_value())
        .bind(*text)
        .bind(caller.principal.membership_id)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("add to a loan"))?;
    }
    let fields: Vec<&str> = texts.iter().map(|(field, _)| field.db_value()).collect();
    audit_change(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        LOAN_ADDED_TO,
        loan_id,
        json!({ "additions": there.len() }),
        json!({ "additions": there.len() + texts.len(), "fields": fields }),
    )
    .await?;
    let after = answer(module, &mut tx, caller, loan_id).await?;
    tx.commit().await?;
    Ok(after)
}

/// One row of `loan_additions`.
pub(crate) struct Row {
    pub id: Uuid,
    pub loan_id: Uuid,
    pub field: LoanAdditionField,
    pub text: String,
    pub at: DateTime<Utc>,
    pub by: Uuid,
}

/// The additions of these loans, oldest first.
pub(crate) async fn rows_of(tx: &mut TenantTx, loans: &[Uuid]) -> Result<Vec<Row>, AppError> {
    type Columns = (Uuid, Uuid, String, String, DateTime<Utc>, Uuid);
    let rows: Vec<Columns> = sqlx::query_as(
        "SELECT id, loan_id, field, body, created_at, added_by_membership_id FROM loan_additions \
         WHERE tenant_id = $1 AND loan_id = ANY($2) ORDER BY created_at, field DESC, id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(loans)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list loan additions"))?;
    rows.into_iter()
        .map(|(id, loan_id, field, text, at, by)| {
            Ok(Row {
                id,
                loan_id,
                field: LoanAdditionField::from_db(&field).ok_or_else(AppError::internal)?,
                text,
                at,
                by,
            })
        })
        .collect()
}

/// Fills [`Loan::additions`], without names on the reader's own loan.
pub(crate) async fn fill(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    loans: &mut [Loan],
) -> Result<(), AppError> {
    let ids: Vec<Uuid> = loans.iter().map(|loan| loan.id).collect();
    let rows = rows_of(tx, &ids).await?;
    if rows.is_empty() {
        return Ok(());
    }
    let reader =
        people::directory::employee_of_membership(tx, caller.principal.membership_id).await?;
    let writers: BTreeSet<Uuid> = rows.iter().map(|row| row.by).collect();
    let writers: Vec<Uuid> = writers.into_iter().collect();
    let people = people::insights::refs_by_employee_or_membership(tx, &writers).await?;
    for loan in loans {
        let own = reader == Some(loan.employee_id);
        loan.additions = rows
            .iter()
            .filter(|row| row.loan_id == loan.id)
            .map(|row| LoanAddition {
                id: row.id,
                field: row.field,
                text: row.text.clone(),
                added_at: Timestamp::from_datetime(row.at),
                added_by: people.get(&row.by).filter(|_| !own).cloned(),
            })
            .collect();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code(input: &LoanAdditionInput) -> (String, String) {
        let error = check(input).unwrap_err();
        (
            error.details[0].field.clone(),
            error.details[0].code.clone(),
        )
    }

    #[test]
    fn an_addition_needs_a_text_of_at_most_500_characters() {
        let empty = LoanAdditionInput {
            guarantor_names: Some("  ".into()),
            note: None,
        };
        assert_eq!(code(&empty), ("guarantor_names".into(), "REQUIRED".into()));
        let long = LoanAdditionInput {
            guarantor_names: None,
            note: Some("x".repeat(MAX_TEXT + 1)),
        };
        assert_eq!(code(&long), ("note".into(), "TOO_LONG".into()));
        let both = LoanAdditionInput {
            guarantor_names: Some(" Synthetic Guarantor ".into()),
            note: Some("x".repeat(MAX_TEXT)),
        };
        let texts = check(&both).unwrap();
        assert_eq!(texts.len(), 2);
        assert_eq!(
            texts[0],
            (LoanAdditionField::Guarantors, "Synthetic Guarantor")
        );
    }
}
