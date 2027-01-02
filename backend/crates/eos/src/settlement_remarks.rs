//! Remarks of HR on a draft settlement, and the files beside its remarks and its additions and deductions (T-0290 S-G, migration
//! 0158).
//!
//! A remark moves no amount. Everything here is written only while the settlement is a DRAFT (409 NOT_DRAFT) and never by the person
//! himself, the account owner excepted (400 `settlement_id` OWN_SETTLEMENT). Remarks and files stay readable afterwards for whoever
//! reads settlements. The files go with their remark or entry, in the same transaction. Logs and the audit never hold a text.

use access::Caller;
use audit::{Action, Actor, RequestMeta};
use chrono::{DateTime, Utc};
use db::TenantTx;
use files::{FileAction, FileOwner, OwnerFuture};
use kernel::{AppError, EmployeeRef, ErrorCode, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::settlement_amounts::{draft_for, record};
use crate::settlements::{self, Settlement};
use crate::{Eos, SETTLEMENT_READ, conflict, invalid, query_failed};

pub const REMARK_ADDED: Action = Action::new("eos.settlement.remark_add");
pub const REMARK_CHANGED: Action = Action::new("eos.settlement.remark_change");
pub const REMARK_DELETED: Action = Action::new("eos.settlement.remark_delete");

/// Remarks of one settlement.
pub const MAX_REMARKS: usize = 50;
const MAX_BODY: usize = 1_000;

/// A remark.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SettlementRemark {
    pub id: Uuid,
    pub body: String,
    /// Send it as `expected_version` to change or delete it.
    pub version: i32,
    pub created_at: Timestamp,
    /// Who wrote it; null for a user without an employee record.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub created_by: Option<EmployeeRef>,
    /// Files that can be opened or are still being checked (`/v1/files`, owner type `eos_settlement_remark`).
    pub file_count: i64,
    /// Files that nobody can open: refused as harmful, or the check could not be done. Not in `file_count`.
    pub unusable_file_count: i64,
    #[serde(skip)]
    pub(crate) created_by_membership_id: Uuid,
}

/// A new remark.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct SettlementRemarkInput {
    /// 1–1000 characters (LENGTH).
    pub body: String,
    /// A UUID made once per opened form and sent again with every retry: stored once. With other content: 409 KEY_REUSED.
    pub idempotency_key: Uuid,
}

#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct SettlementRemarkUpdate {
    /// 1–1000 characters (LENGTH).
    pub body: String,
    /// `version` of the remark as it was read: 409 STALE_VERSION when somebody changed it since.
    pub expected_version: i32,
}

fn check_body(body: &str) -> Result<&str, AppError> {
    let body = body.trim();
    if (1..=MAX_BODY).contains(&body.chars().count()) {
        Ok(body)
    } else {
        Err(invalid("body", "LENGTH"))
    }
}

/// Puts on each of `settlements` its remarks, in the order they were written, without the names of their writers.
pub(crate) async fn fill(
    tx: &mut TenantTx,
    settlements: &mut [Settlement],
) -> Result<(), AppError> {
    let ids: Vec<Uuid> = settlements.iter().map(|one| one.id).collect();
    type Row = (Uuid, Uuid, String, i32, DateTime<Utc>, Uuid);
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT settlement_id, id, body, version, created_at, created_by_membership_id FROM eos_settlement_remarks \
         WHERE tenant_id = $1 AND settlement_id = ANY($2) ORDER BY created_at, id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read settlement remarks"))?;
    if !rows.is_empty() {
        let ids: Vec<Uuid> = rows.iter().map(|row| row.1).collect();
        let counts =
            files::lifecycle::count_of_records(tx, PartFiles::Remark.owner_type(), &ids).await?;
        for (of, id, body, version, at, created_by_membership_id) in rows {
            let count = counts.get(&id).copied().unwrap_or_default();
            if let Some(settlement) = settlements.iter_mut().find(|one| one.id == of) {
                settlement.remarks.push(SettlementRemark {
                    id,
                    body,
                    version,
                    created_at: Timestamp::from_datetime(at),
                    created_by: None,
                    file_count: count.usable,
                    unusable_file_count: count.unusable,
                    created_by_membership_id,
                });
            }
        }
    }
    let entries: Vec<Uuid> = settlements
        .iter()
        .flat_map(|one| one.entries.iter().map(|entry| entry.id))
        .collect();
    if entries.is_empty() {
        return Ok(());
    }
    let counts =
        files::lifecycle::count_of_records(tx, PartFiles::Entry.owner_type(), &entries).await?;
    for entry in settlements.iter_mut().flat_map(|one| &mut one.entries) {
        let count = counts.get(&entry.id).copied().unwrap_or_default();
        entry.file_count = count.usable;
        entry.unusable_file_count = count.unusable;
    }
    Ok(())
}

async fn reload(tx: &mut TenantTx, id: Uuid) -> Result<Settlement, AppError> {
    settlements::load(tx, id)
        .await?
        .ok_or_else(AppError::internal)
}

/// Needs `eos.settlement.manage`. 404 unknown; 409 NOT_DRAFT, `idempotency_key` KEY_REUSED; 400 `settlement_id` OWN_SETTLEMENT,
/// `remarks` TOO_MANY (more than [`MAX_REMARKS`]), `body` LENGTH. Audited without the text.
pub async fn add(
    module: &Eos,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &SettlementRemarkInput,
) -> Result<Settlement, AppError> {
    let body = check_body(&input.body)?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let before = draft_for(&mut tx, caller, id).await?;
    let stored: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT settlement_id, body FROM eos_settlement_remarks WHERE tenant_id = $1 AND idempotency_key = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(input.idempotency_key)
    .fetch_optional(&mut *tx)
    .await
    .map_err(query_failed("read settlement remark by key"))?;
    if let Some((of, stored)) = stored {
        if of == id && stored == body {
            return Ok(before);
        }
        return Err(conflict(
            "This key was already used for something else.",
            "idempotency_key",
            "KEY_REUSED",
        ));
    }
    if before.remarks.len() >= MAX_REMARKS {
        return Err(invalid("remarks", "TOO_MANY"));
    }
    let remark_id: Uuid = sqlx::query_scalar(
        "INSERT INTO eos_settlement_remarks (tenant_id, settlement_id, body, idempotency_key, created_by_membership_id) \
         VALUES ($1, $2, $3, $4, $5) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(body)
    .bind(input.idempotency_key)
    .bind(caller.principal.membership_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("insert settlement remark"))?;
    let facts = json!({ "remark_id": remark_id });
    record(&mut tx, caller, meta, (REMARK_ADDED, id), None, Some(facts)).await?;
    let after = reload(&mut tx, id).await?;
    tx.commit().await?;
    Ok(after)
}

/// 404 for a remark that is not on `draft`; 409 `expected_version` STALE_VERSION.
fn current(draft: &Settlement, remark_id: Uuid, expected_version: i32) -> Result<(), AppError> {
    let remark = draft.remarks.iter().find(|one| one.id == remark_id);
    if remark.ok_or_else(AppError::not_found)?.version == expected_version {
        Ok(())
    } else {
        Err(conflict(
            "Someone else changed this remark. Read it again.",
            "expected_version",
            "STALE_VERSION",
        ))
    }
}

/// Needs `eos.settlement.manage`. 404 unknown settlement or remark; 409 NOT_DRAFT, STALE_VERSION; 400 `settlement_id`
/// OWN_SETTLEMENT, `body` LENGTH. Audited without the text.
pub async fn change(
    module: &Eos,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    (id, remark_id): (Uuid, Uuid),
    input: &SettlementRemarkUpdate,
) -> Result<Settlement, AppError> {
    let body = check_body(&input.body)?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let before = draft_for(&mut tx, caller, id).await?;
    current(&before, remark_id, input.expected_version)?;
    sqlx::query(
        "UPDATE eos_settlement_remarks SET body = $3, version = version + 1 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(remark_id)
    .bind(body)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("change settlement remark"))?;
    let facts = |version: i32| Some(json!({ "remark_id": remark_id, "version": version }));
    record(
        &mut tx,
        caller,
        meta,
        (REMARK_CHANGED, id),
        facts(input.expected_version),
        facts(input.expected_version + 1),
    )
    .await?;
    let after = reload(&mut tx, id).await?;
    tx.commit().await?;
    Ok(after)
}

/// Needs `eos.settlement.manage`. 404 unknown settlement or remark; 409 NOT_DRAFT, STALE_VERSION; 400 `settlement_id`
/// OWN_SETTLEMENT. Its files go with it. Audited without the text.
pub async fn delete(
    module: &Eos,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    (id, remark_id): (Uuid, Uuid),
    expected_version: i32,
) -> Result<Settlement, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let before = draft_for(&mut tx, caller, id).await?;
    current(&before, remark_id, expected_version)?;
    PartFiles::Remark
        .remove(&mut tx, caller, meta, remark_id)
        .await?;
    sqlx::query("DELETE FROM eos_settlement_remarks WHERE tenant_id = $1 AND id = $2")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(remark_id)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("delete settlement remark"))?;
    let facts = json!({ "remark_id": remark_id });
    record(
        &mut tx,
        caller,
        meta,
        (REMARK_DELETED, id),
        Some(facts),
        None,
    )
    .await?;
    let after = reload(&mut tx, id).await?;
    tx.commit().await?;
    Ok(after)
}

// --- files ---------------------------------------------------------------------------------------

/// The files beside an addition or deduction, and beside a remark: both registered in `api::file_owners()`. Who reads settlements
/// opens them; who changes the draft adds and removes them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartFiles {
    Entry,
    Remark,
}

impl FileOwner for PartFiles {
    fn owner_type(&self) -> &'static str {
        match self {
            PartFiles::Entry => "eos_settlement_entry",
            PartFiles::Remark => "eos_settlement_remark",
        }
    }

    fn authorize<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        caller: &'a Caller<'a>,
        owner_id: Uuid,
        action: FileAction,
    ) -> OwnerFuture<'a> {
        Box::pin(self.allow(tx, caller, owner_id, action))
    }
}

impl PartFiles {
    /// 404 for an unknown record, another company's and for a person who may not read settlements. A change needs
    /// `eos.settlement.manage` too (403) and a draft (409 NOT_DRAFT) that is not his own (400).
    async fn allow(
        self,
        tx: &mut TenantTx,
        caller: &Caller<'_>,
        owner_id: Uuid,
        action: FileAction,
    ) -> Result<(), AppError> {
        caller
            .require(tx, SETTLEMENT_READ)
            .await
            .map_err(|error| match error.code {
                ErrorCode::Forbidden => AppError::not_found(),
                _ => error,
            })?;
        let settlement_id = self.settlement_of(tx, owner_id).await?;
        if action == FileAction::Open {
            return Ok(());
        }
        // The settlement stays locked until the file's change is committed: it is not sent, and the record is not deleted, in
        // between.
        draft_for(tx, caller, settlement_id).await?;
        // It may have been deleted while this waited for the lock.
        self.settlement_of(tx, owner_id).await.map(|_| ())
    }

    async fn settlement_of(self, tx: &mut TenantTx, owner_id: Uuid) -> Result<Uuid, AppError> {
        let query = match self {
            PartFiles::Entry => sqlx::query_scalar(
                "SELECT settlement_id FROM eos_settlement_entries WHERE tenant_id = $1 AND id = $2",
            ),
            PartFiles::Remark => sqlx::query_scalar(
                "SELECT settlement_id FROM eos_settlement_remarks WHERE tenant_id = $1 AND id = $2",
            ),
        };
        let found: Option<Uuid> = query
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(owner_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(query_failed("find the record of a file"))?;
        found.ok_or_else(AppError::not_found)
    }

    /// The record is being deleted: its files go with it.
    pub(crate) async fn remove(
        self,
        tx: &mut TenantTx,
        caller: &Caller<'_>,
        meta: &RequestMeta,
        owner_id: Uuid,
    ) -> Result<(), AppError> {
        files::lifecycle::remove_of_record(
            tx,
            &Actor::from_principal(&caller.principal),
            Some(caller.principal.membership_id),
            meta,
            self.owner_type(),
            owner_id,
        )
        .await
        .map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_remark_has_one_to_a_thousand_characters() {
        assert_eq!(check_body(" x ").unwrap(), "x");
        assert!(check_body(&"م".repeat(MAX_BODY)).is_ok());
        for bad in ["  ".to_owned(), "x".repeat(MAX_BODY + 1)] {
            assert_eq!(check_body(&bad).unwrap_err().details[0].code, "LENGTH");
        }
    }

    /// Stored with every file: never change.
    #[test]
    fn the_owner_types_stay() {
        assert_eq!(PartFiles::Entry.owner_type(), "eos_settlement_entry");
        assert_eq!(PartFiles::Remark.owner_type(), "eos_settlement_remark");
    }
}
