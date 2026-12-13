//! The linked record of a task, read for ONE caller with that caller's own rights (D3): the
//! composition root (the api) implements [`RecordReader`] by calling each owning module's `get`
//! service; a 403 / 404 there becomes `access: false` (no state, no facts). This crate never reads
//! another module's tables and never writes them.

use std::future::Future;
use std::pin::Pin;

use access::Caller;

use crate::model::{TaskRecordLink, TaskRecordSummary};

/// The future a [`RecordReader`] returns.
pub type RecordFuture<'a> = Pin<Box<dyn Future<Output = TaskRecordSummary> + Send + 'a>>;

/// Reads a linked record as `caller` may see it. Never fails: any error is "no access".
pub trait RecordReader: Send + Sync {
    fn summary<'a>(&'a self, caller: Caller<'a>, link: TaskRecordLink) -> RecordFuture<'a>;
}

/// A reader that shows no record facts (the worker, tests).
#[derive(Debug, Clone, Copy, Default)]
pub struct NoRecords;

impl RecordReader for NoRecords {
    fn summary<'a>(&'a self, _caller: Caller<'a>, link: TaskRecordLink) -> RecordFuture<'a> {
        Box::pin(async move { TaskRecordSummary::no_access(link) })
    }
}
