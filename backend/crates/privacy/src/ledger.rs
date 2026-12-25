//! The deletion-ledger port (ADR-0013 A1.8 option C, write order of Amendment A2). A deletion of personal data puts an
//! **intent** (ids only: tenant, person, record ids) before its database transaction and **one outcome** after:
//! `Confirmed` once COMMIT succeeded, `Aborted` only on a definite rollback, nothing when the end is unknown (the
//! reconciler decides). After any restore the ledger is replayed, so a restored backup does not bring the data back.
//!
//! The store is an append-only, Object-Lock bucket outside the database (infrastructure, not in this repository
//! yet): until it exists the binaries wire [`LogLedger`], which writes the same entries as structured log events (ids
//! only, never personal data). [`MemoryLedger`] records the entries for tests.

use std::sync::{Arc, Mutex};

use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::PortFuture;

/// One deletion of one person's records.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeletionIntent {
    pub deletion_id: Uuid,
    pub tenant_id: Uuid,
    pub person_id: Uuid,
    /// The table the records are deleted from (a constant, e.g. `time_punch_positions`).
    pub table: &'static str,
    pub record_ids: Vec<Uuid>,
    pub requested_at: DateTime<Utc>,
}

/// How a deletion ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeletionOutcome {
    /// The database committed the delete.
    Confirmed,
    /// The transaction was definitely rolled back; nothing was deleted.
    Aborted,
}

/// The ledger. `intent` must succeed before the delete may run (a failed put fails the deletion).
pub trait DeletionLedger: Send + Sync {
    fn intent<'a>(&'a self, intent: &'a DeletionIntent) -> PortFuture<'a, ()>;
    fn outcome<'a>(&'a self, deletion_id: Uuid, outcome: DeletionOutcome) -> PortFuture<'a, ()>;
}

/// Writes the entries as structured log events (ids and counts only). Stand-in until the ledger bucket exists.
#[derive(Debug, Clone, Copy, Default)]
pub struct LogLedger;

impl DeletionLedger for LogLedger {
    fn intent<'a>(&'a self, intent: &'a DeletionIntent) -> PortFuture<'a, ()> {
        Box::pin(async move {
            let record_ids: Vec<String> = intent.record_ids.iter().map(Uuid::to_string).collect();
            tracing::info!(
                deletion_id = %intent.deletion_id,
                tenant_id = %intent.tenant_id,
                person_id = %intent.person_id,
                table = intent.table,
                records = intent.record_ids.len(),
                record_ids = %record_ids.join(","),
                "deletion ledger intent"
            );
            Ok(())
        })
    }

    fn outcome<'a>(&'a self, deletion_id: Uuid, outcome: DeletionOutcome) -> PortFuture<'a, ()> {
        Box::pin(async move {
            let outcome = match outcome {
                DeletionOutcome::Confirmed => "confirmed",
                DeletionOutcome::Aborted => "aborted",
            };
            tracing::info!(%deletion_id, outcome, "deletion ledger outcome");
            Ok(())
        })
    }
}

/// Keeps every entry in memory (tests).
#[derive(Debug, Clone, Default)]
pub struct MemoryLedger {
    entries: Arc<Mutex<LedgerEntries>>,
}

#[derive(Debug, Clone, Default)]
struct LedgerEntries {
    intents: Vec<DeletionIntent>,
    outcomes: Vec<(Uuid, DeletionOutcome)>,
}

impl MemoryLedger {
    /// The intents written so far.
    pub fn intents(&self) -> Vec<DeletionIntent> {
        self.entries
            .lock()
            .map(|entries| entries.intents.clone())
            .unwrap_or_default()
    }

    /// The outcomes written so far.
    pub fn outcomes(&self) -> Vec<(Uuid, DeletionOutcome)> {
        self.entries
            .lock()
            .map(|entries| entries.outcomes.clone())
            .unwrap_or_default()
    }

    /// Every record id of a confirmed deletion.
    pub fn confirmed_record_ids(&self) -> Vec<Uuid> {
        let outcomes = self.outcomes();
        let mut ids: Vec<Uuid> = self
            .intents()
            .into_iter()
            .filter(|intent| outcomes.contains(&(intent.deletion_id, DeletionOutcome::Confirmed)))
            .flat_map(|intent| intent.record_ids)
            .collect();
        ids.sort_unstable();
        ids
    }
}

impl DeletionLedger for MemoryLedger {
    fn intent<'a>(&'a self, intent: &'a DeletionIntent) -> PortFuture<'a, ()> {
        Box::pin(async move {
            if let Ok(mut entries) = self.entries.lock() {
                entries.intents.push(intent.clone());
            }
            Ok(())
        })
    }

    fn outcome<'a>(&'a self, deletion_id: Uuid, outcome: DeletionOutcome) -> PortFuture<'a, ()> {
        Box::pin(async move {
            if let Ok(mut entries) = self.entries.lock() {
                entries.outcomes.push((deletion_id, outcome));
            }
            Ok(())
        })
    }
}
