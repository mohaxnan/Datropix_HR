//! The payslip PDFs of a whole run as a queued operation (T-0244 S4): one file per employee, made by a job of the
//! worker and kept in the `files` store for [`KEPT_DAYS`] days (migration 0107).
//!
//! - [`start`] (api, `POST …/payslips/pdf` with `Prefer: respond-async` and an `Idempotency-Key`): needs
//!   `payroll.run.read` company-wide, as one payslip's PDF (403 before anything is queued); 404 unknown run; 409
//!   `status` NOT_CALCULATED; 400 `employee_ids` NOT_ALLOWED (the queued form makes every payslip of the run). The
//!   operation keeps the language only. A new operation also queues the removal of its files [`KEPT_DAYS`] later.
//! - [`PayslipFilesHandler`] (worker): as the member who asked (his right checked again), one PDF per payslip with
//!   the same layout as the single download ([`crate::payslip_pdf::prepare`]), each stored with
//!   [`files::store_generated`] and recorded in `payroll_payslip_files` in the same transaction. A retry goes on
//!   where the last attempt stopped (one file per operation and employee). A run calculated again while the files are
//!   made: FAILED `run` RECALCULATED (ask again). Audited once ([`PAYSLIP_FILES_MADE`]), each file once by `files`.
//! - [`list`] (api, `GET /v1/operations/{id}/files`): the files of the operation by employee code, for holders of
//!   `payroll.run.read` (else 404, also another company's operation). `current` says whether the file still shows
//!   the run as it is calculated now.
//! - [`PayslipFiles`] (the `files` owner of type [`OWNER_TYPE`], registered in the api): who opens one file, asked
//!   again at the link and at the download. A payroll reader (`payroll.run.read` company-wide, as for one payslip):
//!   a current file. The employee himself (`payroll.payslip.read_own`): his own current file of a LOCKED run, made
//!   while it was locked, as his own payslip and as long as his pay group shows it (T-0280). Nobody else: 404. Nobody attaches, removes or checks these files again
//!   (403): the worker makes them and the expiry job removes them.
//! - [`ExpireHandler`] (worker): removes the files of an operation [`KEPT_DAYS`] after it was asked for.

use std::collections::BTreeSet;
use std::sync::Arc;

use access::{AccessControl, AccessDenied, Caller};
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, NaiveDate, TimeDelta, Utc};
use db::TenantTx;
use files::{FileAction, FileOwner, GeneratedFile, OwnerFuture};
use jobs::operations::{self, Operation};
use jobs::{BoxFuture, JobContext, JobFailure, JobHandler, JobKind, NewJob, Retry, enqueue};
use kernel::{AppError, ErrorCode, PageInfo, PageRequest, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::group_rights::{GroupRight, may_on_run, on_run};
use crate::pay_group_settings::shown_to_employees;
use crate::payslip_pdf::{self, PayslipLanguage};
use crate::payslips::{PayslipsPdfInput, payslips_of};
use crate::run_operations::{self, requester, worth_another_attempt};
use crate::runs::{self, RunStatus};
use crate::{PAYSLIP_READ_OWN, Payroll, conflict, invalid, query_failed};

/// Makes the payslip files of a run.
pub const PAYSLIP_FILES_JOB: JobKind = JobKind::from_static("payroll.run.payslip_files");
/// Removes the payslip files of an operation when their time is over.
pub const EXPIRE_JOB: JobKind = JobKind::from_static("payroll.run.payslip_files_expire");
/// The `owner_type` of these files (stored with every file: never changes).
pub const OWNER_TYPE: &str = "payroll_payslip_file";
/// How long the files of one operation are kept (days after it was asked for); then they are removed.
pub const KEPT_DAYS: i64 = 7;
/// The `outcome` of a finished operation.
pub const FILES_READY: &str = "FILES_READY";
/// 409 `run`: the run was calculated again while its files were made.
pub const RECALCULATED: &str = "RECALCULATED";
/// The payslip files of a run were made: the run, the operation, how many; never their content.
pub const PAYSLIP_FILES_MADE: Action = Action::new("payroll.payslip.files_made");
/// The removals of one expiry job are made in transactions of at most this many files.
const REMOVE_BATCH: i64 = 200;

/// Queues the payslip files of `run_id` (see the module docs).
pub async fn start(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    run_id: Uuid,
    idempotency_key: Uuid,
    input: &PayslipsPdfInput,
) -> Result<Operation, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    on_run(&mut tx, caller, GroupRight::View, run_id).await?;
    if input.employee_ids.is_some() {
        return Err(invalid("employee_ids", "NOT_ALLOWED"));
    }
    runs::load(&mut tx, run_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    let calculated: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM payroll_payslips WHERE tenant_id = $1 AND run_id = $2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("does a run have payslips"))?;
    if !calculated {
        return Err(not_calculated());
    }
    let language = input.language.unwrap_or_default();
    let started = run_operations::queue(
        &mut tx,
        caller,
        meta,
        PAYSLIP_FILES_JOB,
        run_id,
        idempotency_key,
        json!({ "language": language }),
    )
    .await?;
    if started.created {
        let expire = NewJob::new(EXPIRE_JOB, json!({ "operation_id": started.operation.id }))
            .run_at(started.operation.created_at + TimeDelta::days(KEPT_DAYS))
            .retry(Retry::UpTo(run_operations::ATTEMPTS));
        enqueue(&mut tx, expire).await?;
    }
    tx.commit().await?;
    tracing::info!(operation_id = %started.operation.id, run_id = %run_id, "payslip files queued");
    Ok(started.operation)
}

fn not_calculated() -> AppError {
    conflict(
        "The run has no payslips yet: calculate it first.",
        "status",
        "NOT_CALCULATED",
    )
}

/// One file of an operation that made the payslip PDFs of a run (T-0244 S4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayslipFile {
    pub employee_id: Uuid,
    pub employee_code: String,
    /// Open it with createFileLink (a link for the caller only, for a few minutes).
    pub file_id: Uuid,
    /// True while the run is as it was calculated when the file was made; false = calculated again (or deleted)
    /// since: the file no longer opens, ask for new files.
    pub current: bool,
    /// The run was locked when the file was made (else every page says DRAFT).
    pub made_while_locked: bool,
    pub created_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayslipFilePage {
    /// By employee code.
    pub items: Vec<PayslipFile>,
    /// When the files of this operation are removed.
    pub expires_at: Timestamp,
    pub page: PageInfo,
}

/// employee_id, employee_code, file_id, current, made_while_locked, created_at.
type FileRow = (Uuid, String, Uuid, bool, bool, DateTime<Utc>);

/// The files of `operation_id` (see the module docs). 400 `cursor` INVALID_VALUE.
pub async fn list(
    module: &Payroll,
    caller: &Caller<'_>,
    operation_id: Uuid,
    page: &PageRequest,
) -> Result<PayslipFilePage, AppError> {
    let after = page.cursor.clone();
    if after
        .as_deref()
        .is_some_and(|cursor| cursor.is_empty() || cursor.len() > 30)
    {
        return Err(invalid("cursor", "INVALID_VALUE"));
    }
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let operation = operations::find(&mut tx, operation_id)
        .await?
        .filter(|operation| operation.kind == PAYSLIP_FILES_JOB.as_str())
        .ok_or_else(AppError::not_found)?;
    on_run(&mut tx, caller, GroupRight::View, operation.subject_id)
        .await
        .map_err(hidden_when_forbidden)?;
    let rows: Vec<FileRow> = sqlx::query_as(
        "SELECT f.employee_id, f.employee_code, f.file_id, \
                COALESCE(r.calculated_at = f.run_calculated_at, false), f.made_while_locked, f.created_at \
         FROM payroll_payslip_files f \
         LEFT JOIN payroll_runs r ON r.tenant_id = f.tenant_id AND r.id = f.run_id \
         WHERE f.tenant_id = $1 AND f.operation_id = $2 AND ($3::text IS NULL OR f.employee_code > $3) \
         ORDER BY f.employee_code LIMIT $4",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(operation_id)
    .bind(after)
    .bind(i64::from(page.limit) + 1)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list payslip files"))?;
    tx.commit().await?;
    let mut items: Vec<PayslipFile> = rows
        .into_iter()
        .map(
            |(employee_id, employee_code, file_id, current, made_while_locked, created_at)| {
                PayslipFile {
                    employee_id,
                    employee_code,
                    file_id,
                    current,
                    made_while_locked,
                    created_at: Timestamp::from_datetime(created_at),
                }
            },
        )
        .collect();
    let limit = usize::try_from(page.limit).unwrap_or(usize::MAX);
    let page = if items.len() > limit {
        items.truncate(limit);
        match items.last() {
            Some(last) => {
                PageInfo::more(last.employee_code.clone()).map_err(|_| AppError::internal())?
            }
            None => PageInfo::last(),
        }
    } else {
        PageInfo::last()
    };
    Ok(PayslipFilePage {
        items,
        expires_at: Timestamp::from_datetime(expires_at(operation.created_at)),
        page,
    })
}

fn expires_at(asked_at: DateTime<Utc>) -> DateTime<Utc> {
    asked_at + TimeDelta::days(KEPT_DAYS)
}

fn hidden_when_forbidden(error: AppError) -> AppError {
    match error.code {
        ErrorCode::Forbidden => AppError::not_found(),
        _ => error,
    }
}

/// Registered in `api::file_owners()`.
#[derive(Debug, Clone, Copy, Default)]
pub struct PayslipFiles;

impl FileOwner for PayslipFiles {
    fn owner_type(&self) -> &'static str {
        OWNER_TYPE
    }

    fn authorize<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        caller: &'a Caller<'a>,
        owner_id: Uuid,
        action: FileAction,
    ) -> OwnerFuture<'a> {
        Box::pin(authorize(tx, caller, owner_id, action))
    }
}

/// Today in Saudi Arabia. The files module asks its owners without a clock.
pub(crate) async fn today(tx: &mut TenantTx) -> Result<NaiveDate, AppError> {
    sqlx::query_scalar("SELECT (now() AT TIME ZONE 'Asia/Riyadh')::date")
        .fetch_one(&mut **tx)
        .await
        .map_err(query_failed("read today"))
}

/// See the module docs: 404 for anyone who may not open the file (and an unknown one), 403 for any change, 409
/// `status` RECALCULATED for a payroll reader's file of an older calculation.
async fn authorize(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    owner_ref: Uuid,
    action: FileAction,
) -> Result<(), AppError> {
    let found: Option<(Uuid, Uuid, DateTime<Utc>, bool)> = sqlx::query_as(
        "SELECT run_id, employee_id, run_calculated_at, made_while_locked FROM payroll_payslip_files \
         WHERE tenant_id = $1 AND owner_ref = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(owner_ref)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find the payslip of a file"))?;
    let (run_id, employee_id, made_from, made_while_locked) =
        found.ok_or_else(AppError::not_found)?;
    let reader = may_on_run(tx, caller, GroupRight::View, run_id).await?;
    let run = runs::load(tx, run_id).await?;
    let current = run.as_ref().is_some_and(|run| {
        run.calculated_at
            .is_some_and(|at| at.as_datetime() == made_from)
    });
    let today = today(tx).await?;
    let allowed = if reader {
        true
    } else {
        let own = own_employee(tx, caller).await? == Some(employee_id);
        match run.as_ref() {
            Some(run) if own && made_while_locked && current => {
                shown_to_employees(tx, run, today).await?
            }
            _ => false,
        }
    };
    if !allowed {
        return Err(AppError::not_found());
    }
    if action != FileAction::Open {
        return Err(AccessDenied.into());
    }
    if !current {
        return Err(conflict(
            "The payroll run was calculated again since this file was made: ask for new files.",
            "status",
            RECALCULATED,
        ));
    }
    Ok(())
}

/// The caller's employee when he holds `payroll.payslip.read_own`, else None.
async fn own_employee(tx: &mut TenantTx, caller: &Caller<'_>) -> Result<Option<Uuid>, AppError> {
    match caller.grants(tx, PAYSLIP_READ_OWN).await {
        Ok(_) => {
            people::directory::employee_of_membership(tx, caller.principal.membership_id).await
        }
        Err(error) if error.code == ErrorCode::Forbidden => Ok(None),
        Err(error) => Err(error),
    }
}

/// The job of [`PAYSLIP_FILES_JOB`] (registered in `bins/worker` with `access::RoleAccess` and the files backend;
/// without a backend every operation fails 503).
#[derive(Clone)]
pub struct PayslipFilesHandler {
    pub module: Payroll,
    pub access: Arc<dyn AccessControl>,
    pub files: Option<files::Backend>,
}

impl JobHandler for PayslipFilesHandler {
    fn run<'a>(&'a self, job: &'a JobContext) -> BoxFuture<'a, Result<(), JobFailure>> {
        Box::pin(self.make_files(job))
    }
}

#[derive(Deserialize)]
struct Request {
    #[serde(default)]
    language: PayslipLanguage,
}

impl PayslipFilesHandler {
    async fn make_files(&self, job: &JobContext) -> Result<(), JobFailure> {
        let Some(operation) = operations::begin_attempt(job).await? else {
            return Ok(());
        };
        let Some(backend) = &self.files else {
            let off = AppError::new(
                ErrorCode::ServiceUnavailable,
                "File storage is not set up on this worker.",
            );
            return operations::fail(job, operation.id, &off).await;
        };
        let Some(principal) = requester(job, operation.requested_by_membership_id).await? else {
            return operations::fail(job, operation.id, &AppError::from(AccessDenied)).await;
        };
        let caller = Caller {
            principal,
            access: self.access.as_ref(),
        };
        let language = serde_json::from_value::<Request>(operation.request.clone())
            .map_err(|_| JobFailure::permanent("payslip files operation without its language"))?
            .language;
        let made = Box::pin(self.make(backend, &caller, &operation, language)).await;
        match made {
            Ok(()) => operations::succeed(job, operation.id, FILES_READY).await,
            Err(error) if worth_another_attempt(&error) && job.attempt < job.max_attempts => {
                operations::requeue(job, operation.id).await?;
                Err(JobFailure::retry("payslip files: busy or server error"))
            }
            Err(error) => {
                tracing::info!(operation_id = %operation.id, code = ?error.code, "payslip files refused");
                operations::fail(job, operation.id, &error).await
            }
        }
    }

    async fn make(
        &self,
        backend: &files::Backend,
        caller: &Caller<'_>,
        operation: &Operation,
        language: PayslipLanguage,
    ) -> Result<(), AppError> {
        let database = self.module.database();
        let tenant = caller.principal.tenant;
        let run_id = operation.subject_id;
        let mut tx = database.begin_tenant(&tenant).await?;
        on_run(&mut tx, caller, GroupRight::View, run_id).await?;
        let run = runs::load(&mut tx, run_id)
            .await?
            .ok_or_else(AppError::not_found)?;
        let version = run.calculated_at.ok_or_else(not_calculated)?;
        let people: Vec<Uuid> = sqlx::query_scalar(
            "SELECT employee_id FROM payroll_payslips WHERE tenant_id = $1 AND run_id = $2 ORDER BY employee_code",
        )
        .bind(tenant.tenant_id.as_uuid())
        .bind(run_id)
        .fetch_all(&mut *tx)
        .await
        .map_err(query_failed("list the people of a run"))?;
        if people.is_empty() {
            return Err(not_calculated());
        }
        let done: BTreeSet<Uuid> = sqlx::query_scalar(
            "SELECT employee_id FROM payroll_payslip_files WHERE tenant_id = $1 AND operation_id = $2",
        )
        .bind(tenant.tenant_id.as_uuid())
        .bind(operation.id)
        .fetch_all(&mut *tx)
        .await
        .map_err(query_failed("list the payslip files made"))?
        .into_iter()
        .collect();
        tx.commit().await?;
        let actor = Actor::from_principal(&caller.principal);
        let meta = RequestMeta {
            request_id: operation.request_id,
            ip: None,
        };
        for employee_id in people.iter().filter(|id| !done.contains(*id)) {
            // The payslip first, then the run: a calculation that commits in between is seen as a new version.
            let mut tx = database.begin_tenant(&tenant).await?;
            let payslip = payslips_of(&mut tx, run_id, Some(*employee_id))
                .await?
                .into_iter()
                .next()
                .ok_or_else(recalculated)?;
            let now = runs::load(&mut tx, run_id)
                .await?
                .ok_or_else(recalculated)?;
            if now.calculated_at != Some(version) {
                return Err(recalculated());
            }
            let prepared =
                payslip_pdf::prepare(&mut tx, &payslip, &now, language, self.module.today())
                    .await?;
            tx.commit().await?;
            let pdf = prepared.render().await?;
            let owner_ref = Uuid::now_v7();
            let (mut tx, file_id) = files::store_generated(
                backend,
                database,
                &tenant,
                &actor,
                &meta,
                &GeneratedFile {
                    owner_type: OWNER_TYPE,
                    owner_id: owner_ref,
                    file_name: &pdf.file_name,
                    content_type: "application/pdf",
                    bytes: &pdf.bytes,
                    made_for_membership_id: caller.principal.membership_id,
                },
            )
            .await?;
            sqlx::query(
                "INSERT INTO payroll_payslip_files (tenant_id, operation_id, run_id, employee_id, employee_code, \
                 file_id, owner_ref, run_calculated_at, made_while_locked) \
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
            )
            .bind(tenant.tenant_id.as_uuid())
            .bind(operation.id)
            .bind(run_id)
            .bind(employee_id)
            .bind(&payslip.employee_code)
            .bind(file_id)
            .bind(owner_ref)
            .bind(version.as_datetime())
            .bind(now.status == RunStatus::Locked)
            .execute(&mut *tx)
            .await
            .map_err(query_failed("record a payslip file"))?;
            tx.commit().await?;
        }
        let mut tx = database.begin_tenant(&tenant).await?;
        audit::record(
            &mut tx,
            &actor,
            &meta,
            AuditEvent {
                action: PAYSLIP_FILES_MADE,
                entity_type: "payroll_run",
                entity_id: Some(run_id),
                before: None,
                after: Some(json!({
                    "operation_id": operation.id, "language": language, "payslip_count": people.len(),
                })),
            },
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }
}

fn recalculated() -> AppError {
    conflict(
        "The payroll run was calculated again while its payslip files were made: ask again.",
        "run",
        RECALCULATED,
    )
}

/// The job of [`EXPIRE_JOB`]: removes every file of the operation (the `files` sweep then deletes the bytes).
#[derive(Debug, Clone, Copy, Default)]
pub struct ExpireHandler;

#[derive(Deserialize)]
struct ExpirePayload {
    operation_id: Uuid,
}

impl JobHandler for ExpireHandler {
    fn run<'a>(&'a self, job: &'a JobContext) -> BoxFuture<'a, Result<(), JobFailure>> {
        Box::pin(expire(job))
    }
}

async fn expire(job: &JobContext) -> Result<(), JobFailure> {
    let ExpirePayload { operation_id } = job.payload_as()?;
    let retry = |_: AppError| JobFailure::retry("payslip files: removal failed");
    let mut after: Option<Uuid> = None;
    loop {
        let mut tx = job.begin().await?;
        let refs: Vec<Uuid> = sqlx::query_scalar(
            "SELECT owner_ref FROM payroll_payslip_files WHERE tenant_id = $1 AND operation_id = $2 \
             AND ($3::uuid IS NULL OR owner_ref > $3) ORDER BY owner_ref LIMIT $4",
        )
        .bind(job.tenant.tenant_id.as_uuid())
        .bind(operation_id)
        .bind(after)
        .bind(REMOVE_BATCH)
        .fetch_all(&mut *tx)
        .await
        .map_err(|error| JobFailure::from(db::DbError::from(error)))?;
        for owner_ref in &refs {
            files::lifecycle::remove_of_record(
                &mut tx,
                &Actor::System,
                None,
                &RequestMeta::default(),
                OWNER_TYPE,
                *owner_ref,
            )
            .await
            .map_err(retry)?;
        }
        tx.commit().await?;
        let full = i64::try_from(refs.len()).is_ok_and(|count| count == REMOVE_BATCH);
        match refs.last() {
            Some(last) if full => after = Some(*last),
            _ => return Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_files_are_kept_a_week() {
        assert_eq!(KEPT_DAYS, 7);
        let asked = Utc::now();
        assert_eq!(expires_at(asked) - asked, TimeDelta::days(7));
    }

    #[test]
    fn kinds_and_owner_type_are_well_formed() {
        assert!(jobs::is_valid_name(PAYSLIP_FILES_JOB.as_str()));
        assert!(jobs::is_valid_name(EXPIRE_JOB.as_str()));
        assert!(files::content::is_owner_type(OWNER_TYPE));
    }

    #[test]
    fn only_a_forbidden_answer_is_hidden() {
        assert_eq!(
            hidden_when_forbidden(AppError::from(AccessDenied)).code,
            ErrorCode::NotFound
        );
        assert_eq!(
            hidden_when_forbidden(AppError::internal()).code,
            ErrorCode::Internal
        );
    }
}
