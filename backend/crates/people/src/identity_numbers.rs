//! The whole identity numbers of an employee (T-0116 q818-1). Every read of the employee record, his drafts, the
//! pre-hire review, the employee list and its file, the person summary PDF and his identity documents shows the
//! national ID, iqama and passport numbers (and every document number) MASKED: last 4 characters only. The whole
//! number is shown here, one at a time, with the right of the account numbers (`people.payroll_details.reveal`, HR
//! admin by default) and `people.employee.read`, both company-wide. Every reveal is audited
//! (`people.employee.identity_number.reveal` on the employee: who, whom, which number and whether one was recorded,
//! never the number). The search and the duplicate checks run on the blind index of the whole number and never see
//! the mask. The new hire's own pre-hire form keeps his own numbers whole (orch decision #818-3).

use audit::{Action, Actor, AuditEvent, RequestMeta};
use kernel::AppError;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::documents::{self, DocumentType};
use crate::employees;
use crate::{Ctx, EMPLOYEE_READ, PAYROLL_DETAILS_REVEAL};

/// One whole identity number shown to a reader: who, whom, which number; never the value.
pub const IDENTITY_NUMBER_REVEALED: Action = Action::new("people.employee.identity_number.reveal");

/// An identity number of the employee record that [`reveal`] shows whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum IdentityNumberField {
    NationalId,
    IqamaNumber,
    PassportNumber,
}

impl IdentityNumberField {
    const fn code(self) -> &'static str {
        match self {
            IdentityNumberField::NationalId => "NATIONAL_ID",
            IdentityNumberField::IqamaNumber => "IQAMA_NUMBER",
            IdentityNumberField::PassportNumber => "PASSPORT_NUMBER",
        }
    }
}

/// Which number to show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct IdentityNumberRevealInput {
    pub field: IdentityNumberField,
}

/// One whole identity number of an employee (personal data: never cached, never logged).
#[derive(Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct IdentityNumberRevealed {
    pub employee_id: Uuid,
    pub field: IdentityNumberField,
    /// The whole number; null when none is recorded.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub value: Option<String>,
}

impl std::fmt::Debug for IdentityNumberRevealed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IdentityNumberRevealed")
            .field("employee_id", &self.employee_id)
            .field("field", &self.field)
            .finish_non_exhaustive()
    }
}

/// The whole number of one identity document (personal data: never cached, never logged).
#[derive(Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct DocumentNumberRevealed {
    pub employee_id: Uuid,
    pub document_id: Uuid,
    pub document_type: DocumentType,
    pub number: String,
}

impl std::fmt::Debug for DocumentNumberRevealed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DocumentNumberRevealed")
            .field("employee_id", &self.employee_id)
            .field("document_id", &self.document_id)
            .field("document_type", &self.document_type)
            .finish_non_exhaustive()
    }
}

/// Shows one identity number of the employee record whole. Needs `people.payroll_details.reveal` and
/// `people.employee.read`, both for the whole company. 404 unknown employee. Audited.
pub async fn reveal(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
    input: &IdentityNumberRevealInput,
) -> Result<IdentityNumberRevealed, AppError> {
    let mut tx = ctx.begin(PAYROLL_DETAILS_REVEAL).await?;
    ctx.caller.require(&mut tx, EMPLOYEE_READ).await?;
    let stored = employees::stored_numbers(&mut tx, ctx.keyring, employee_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    let value = match input.field {
        IdentityNumberField::NationalId => stored.national_id,
        IdentityNumberField::IqamaNumber => stored.iqama_number,
        IdentityNumberField::PassportNumber => stored.passport_number,
    };
    let after = json!({
        "field": input.field.code(),
        "recorded": value.is_some(),
    });
    record(&mut tx, ctx, meta, employee_id, after).await?;
    tx.commit().await?;
    Ok(IdentityNumberRevealed {
        employee_id,
        field: input.field,
        value,
    })
}

/// Shows the number of one identity document of the employee whole. The rights of [`reveal`]; 404 when the
/// document is not one of his. Audited on the employee (field DOCUMENT_NUMBER, the document and its type).
pub async fn reveal_document(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
    document_id: Uuid,
) -> Result<DocumentNumberRevealed, AppError> {
    let mut tx = ctx.begin(PAYROLL_DETAILS_REVEAL).await?;
    ctx.caller.require(&mut tx, EMPLOYEE_READ).await?;
    let (document_type, number) =
        documents::stored_number(&mut tx, ctx.keyring, employee_id, document_id)
            .await?
            .ok_or_else(AppError::not_found)?;
    let after = json!({
        "field": "DOCUMENT_NUMBER",
        "document_id": document_id,
        "document_type": document_type.db_value(),
        "recorded": true,
    });
    record(&mut tx, ctx, meta, employee_id, after).await?;
    tx.commit().await?;
    Ok(DocumentNumberRevealed {
        employee_id,
        document_id,
        document_type,
        number,
    })
}

async fn record(
    tx: &mut db::TenantTx,
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
    after: Value,
) -> Result<(), AppError> {
    audit::record(
        tx,
        &Actor::from_principal(&ctx.caller.principal),
        meta,
        AuditEvent {
            action: IDENTITY_NUMBER_REVEALED,
            entity_type: "employee",
            entity_id: Some(employee_id),
            before: None,
            after: Some(after),
        },
    )
    .await?;
    Ok(())
}
