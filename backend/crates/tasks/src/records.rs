//! The linked record of a task, read for ONE caller with that caller's own rights (D3): the
//! composition root (the api) implements [`RecordReader`] by calling each owning module's `get`
//! service; a 403 / 404 there becomes `access: false` (no state, no facts). This crate never reads
//! another module's tables and never writes them.

use std::future::Future;
use std::pin::Pin;

use access::Caller;
use kernel::TenantContext;
use uuid::Uuid;

use crate::model::{TaskRecordBrief, TaskRecordLink, TaskRecordSummary};

/// The future a [`RecordReader`] returns.
pub type RecordFuture<'a> = Pin<Box<dyn Future<Output = TaskRecordSummary> + Send + 'a>>;

/// The future of [`RecordReader::request_brief`].
pub type BriefFuture<'a> = Pin<Box<dyn Future<Output = Option<TaskRecordBrief>> + Send + 'a>>;

/// Reads a linked record as `caller` may see it. Never fails: any error is "no access".
pub trait RecordReader: Send + Sync {
    fn summary<'a>(&'a self, caller: Caller<'a>, link: TaskRecordLink) -> RecordFuture<'a>;

    /// The little that whoever does a task may read of the request a rule made it for, although the
    /// request is out of his reach (T-0230). The caller of this function has checked that he does the
    /// task; WHAT is readable is decided by `approvals::task_brief`. Default: nothing.
    fn request_brief<'a>(&'a self, _tenant: TenantContext, _request_id: Uuid) -> BriefFuture<'a> {
        Box::pin(async { None })
    }
}

/// A reader that shows no record facts (the worker, tests).
#[derive(Debug, Clone, Copy, Default)]
pub struct NoRecords;

impl RecordReader for NoRecords {
    fn summary<'a>(&'a self, _caller: Caller<'a>, link: TaskRecordLink) -> RecordFuture<'a> {
        Box::pin(async move { TaskRecordSummary::no_access(link) })
    }
}
