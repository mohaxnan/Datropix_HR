//! The audit log as its reader may see it (T-0299): without the events of a request about himself that he must not know of
//! ([`crate::kinds`] `subject_told`) and of the record it is for. They are left out of the pages and of their cursor, and a filter for
//! one finds nothing, so nothing shows that something is missing. The events stay whole for everybody else. He does not get them later
//! either: what he is told of then, a violation, has events of its own.

use access::Caller;
use audit::{AuditEventPage, AuditFilter};
use kernel::{AppError, PageRequest};
use uuid::Uuid;

use crate::Approvals;

/// One page of the log, newest first. Needs `platform.audit.read`.
pub async fn list(
    engine: &Approvals,
    caller: &Caller<'_>,
    filter: &AuditFilter,
    page: &PageRequest,
) -> Result<AuditEventPage, AppError> {
    let mut hidden = hidden_from(engine, caller).await?;
    loop {
        let events = audit::list(&engine.database, caller, filter, page, &hidden).await?;
        // A request sent in between has its events in the page: read again without them.
        let now = hidden_from(engine, caller).await?;
        if now == hidden {
            return Ok(events);
        }
        hidden = now;
    }
}

async fn hidden_from(engine: &Approvals, caller: &Caller<'_>) -> Result<Vec<Uuid>, AppError> {
    let mut tx = engine
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let me = caller.principal.membership_id;
    let hidden = crate::requests::untold_about(&mut tx, engine.org.as_ref(), me).await?;
    tx.commit().await?;
    Ok(hidden)
}
