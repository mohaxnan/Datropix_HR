//! Asks for the attendance sheets of the drafts that exist when a company turns `final_needs_sheet` on (T-0326).
//!
//! Bounded: [`BATCH`] settlements a run, each in its own short transaction, then the next run is enqueued. Repeatable: a settlement with a
//! request or a fitting decision is left alone ([`settlement_sheets::ask_by_system`]), and one that was sent or cancelled meanwhile too. When
//! the company turned the condition off again a run does nothing. One settlement that fails stops no other one: the run is repeated, and
//! after the last attempt it goes on with the rest; such a settlement says that its sheet is missing, and recalculating it asks again.

use jobs::{BoxFuture, JobContext, JobFailure, JobHandler, JobKind, NewJob, Retry};
use kernel::AppError;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::settlement_settings::needs_sheet;
use crate::{Eos, query_failed, settlement_sheets, settlements};

pub const ASK_JOB: JobKind = JobKind::from_static("eos.settlement.ask_sheets");
/// Drafts of one run.
pub const BATCH: usize = 25;

#[derive(Debug, Default, Deserialize)]
struct Payload {
    /// The last settlement the run before looked at.
    #[serde(default)]
    after: Option<Uuid>,
}

/// The first run.
pub(crate) fn first() -> NewJob {
    NewJob::new(ASK_JOB, json!({})).retry(Retry::UpTo(5))
}

fn next(after: Uuid) -> NewJob {
    NewJob::new(ASK_JOB, json!({ "after": after })).retry(Retry::UpTo(5))
}

/// What one run did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Ran {
    pub seen: usize,
    pub asked: usize,
    pub failed: usize,
}

/// The [`ASK_JOB`] handler (registered in `bins/worker`).
#[derive(Clone)]
pub struct AskHandler {
    pub module: Eos,
}

impl JobHandler for AskHandler {
    fn run<'a>(&'a self, job: &'a JobContext) -> BoxFuture<'a, Result<(), JobFailure>> {
        Box::pin(async move { run(&self.module, job).await.map(|_| ()) })
    }
}

/// One run (see the module docs).
pub async fn run(module: &Eos, job: &JobContext) -> Result<Ran, JobFailure> {
    let payload: Payload = job.payload_as()?;
    let drafts = drafts(job, payload.after)
        .await
        .map_err(|_| JobFailure::retry("read the drafts failed"))?;
    let mut ran = Ran {
        seen: drafts.len(),
        ..Ran::default()
    };
    for (settlement, made_by) in &drafts {
        match ask(module, job, *settlement, *made_by).await {
            Ok(true) => ran.asked += 1,
            Ok(false) => {}
            Err(error) => {
                tracing::error!(code = ?error.code, "an attendance sheet of a settlement was not asked for");
                ran.failed += 1;
            }
        }
    }
    if ran.failed > 0 && job.attempt < job.max_attempts {
        return Err(JobFailure::retry("some sheets were not asked for"));
    }
    if let Some((last, _)) = drafts.last().filter(|_| drafts.len() == BATCH) {
        let mut tx = job.begin().await?;
        jobs::enqueue(&mut tx, next(*last)).await?;
        tx.commit().await?;
    }
    tracing::info!(
        asked = ran.asked,
        failed = ran.failed,
        "asked for attendance sheets of settlements"
    );
    if ran.failed > 0 {
        return Err(JobFailure::permanent("some sheets were not asked for"));
    }
    Ok(ran)
}

/// The next drafts, each with the membership that made it. None once the company does not want the sheets.
async fn drafts(
    job: &JobContext,
    after: Option<Uuid>,
) -> Result<Vec<(Uuid, Option<Uuid>)>, AppError> {
    let mut tx = job.begin().await?;
    if !needs_sheet(&mut tx).await? {
        return Ok(Vec::new());
    }
    let found = sqlx::query_as(
        "SELECT id, created_by_membership_id FROM eos_settlements \
         WHERE tenant_id = $1 AND status = 'DRAFT' AND ($2::uuid IS NULL OR id > $2) ORDER BY id LIMIT $3",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(after)
    .bind(i64::try_from(BATCH).map_err(|_| AppError::internal())?)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("read the drafts without an attendance sheet"))?;
    tx.commit().await?;
    Ok(found)
}

async fn ask(
    module: &Eos,
    job: &JobContext,
    settlement: Uuid,
    made_by: Option<Uuid>,
) -> Result<bool, AppError> {
    let mut tx = job.begin().await?;
    let mut current = settlements::lock(&mut tx, settlement).await?;
    let asked = settlement_sheets::ask_by_system(module, &mut tx, &mut current, made_by).await?;
    tx.commit().await?;
    Ok(asked)
}
