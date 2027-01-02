//! Read-only discipline views for the reports module (card T-0129). No permission check: the caller
//! (the `reports` crate) checks `discipline.violation.read` together with its own permission and
//! passes only employees in its scope. The investigation notes are never read.

use chrono::NaiveDate;
use db::TenantTx;
use kernel::AppError;
use uuid::Uuid;

use crate::query_failed;
use crate::rules::PenaltyKind;
use crate::violations::ViolationStatus;

/// One recorded violation, without its investigation text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ViolationFact {
    pub violation_id: Uuid,
    pub employee_id: Uuid,
    pub violation_code: String,
    /// The violation type's names (`None` when the type was removed from the table).
    pub name_ar: Option<String>,
    pub name_en: Option<String>,
    pub occurred_on: NaiveDate,
    pub penalty_kind: PenaltyKind,
    pub status: ViolationStatus,
    /// Halalas the penalty takes (DEDUCTION / SUSPENSION; 0 otherwise).
    pub deduction_amount: i64,
}

/// The violations of `employee_ids` that occurred in `from..=to`, by date. Without those of the member `reader` himself that he was not
/// told of yet (T-0327).
pub async fn violations_between(
    tx: &mut TenantTx,
    reader: Uuid,
    employee_ids: &[Uuid],
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<ViolationFact>, AppError> {
    type Row = (
        Uuid,
        Uuid,
        String,
        Option<String>,
        Option<String>,
        NaiveDate,
        String,
        String,
        i64,
    );
    let own = people::directory::employee_of_membership(tx, reader).await?;
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT v.id, v.employee_id, v.violation_code, t.name_ar, t.name_en, v.occurred_on, \
           v.penalty_kind, v.status, v.deduction_amount \
         FROM discipline_violations v \
         LEFT JOIN discipline_violation_types t ON t.tenant_id = v.tenant_id AND t.code = v.violation_code \
         WHERE v.tenant_id = $1 AND v.employee_id = ANY($2) AND v.occurred_on BETWEEN $3 AND $4 \
           AND NOT (v.employee_id IS NOT DISTINCT FROM $5 AND v.tell_by_task AND v.told_at IS NULL) \
         ORDER BY v.occurred_on, v.id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_ids)
    .bind(from)
    .bind(to)
    .bind(own)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list violations for a report"))?;
    rows.into_iter()
        .map(
            |(id, employee_id, code, name_ar, name_en, occurred_on, kind, status, amount)| {
                Ok(ViolationFact {
                    violation_id: id,
                    employee_id,
                    violation_code: code,
                    name_ar,
                    name_en,
                    occurred_on,
                    penalty_kind: PenaltyKind::from_db(&kind).ok_or_else(AppError::internal)?,
                    status: ViolationStatus::from_db(&status).ok_or_else(AppError::internal)?,
                    deduction_amount: amount,
                })
            },
        )
        .collect()
}
