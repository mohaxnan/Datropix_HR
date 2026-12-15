//! The port to the module that owns the record a file belongs to. `files` is layer 1 and knows no
//! module above it: the api registers one [`FileOwner`] per `owner_type`.

use std::collections::HashMap;
use std::sync::Arc;

use access::{AccessDenied, Caller};
use db::TenantTx;
use kernel::{AppError, ErrorCode};
use uuid::Uuid;

/// What the caller wants to do with a file of the record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FileAction {
    /// Add a file to the record.
    Attach,
    /// See that the file exists, and open it.
    Open,
    /// Remove the file (or replace it).
    Remove,
}

pub type OwnerFuture<'a> = ::jobs::BoxFuture<'a, Result<(), AppError>>;

/// Implemented by the owning module.
pub trait FileOwner: Send + Sync + 'static {
    /// The code stored with the file, `^[a-z][a-z0-9_]{0,62}$`. Never changes.
    fn owner_type(&self) -> &'static str;

    /// `Ok` only when the record exists in the tenant of `tx` and `caller` may do `action`.
    /// Otherwise: NOT_FOUND when the caller must not learn that the record exists, FORBIDDEN when
    /// he may know it, CONFLICT when the record's state forbids the change (a locked month).
    fn authorize<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        caller: &'a Caller<'a>,
        owner_id: Uuid,
        action: FileAction,
    ) -> OwnerFuture<'a>;
}

/// The registered owners. Empty = every access to every file is refused.
#[derive(Clone, Default)]
pub struct Owners(HashMap<&'static str, Arc<dyn FileOwner>>);

impl Owners {
    pub fn none() -> Self {
        Owners::default()
    }

    /// The last registration of a type wins.
    #[must_use]
    pub fn with(mut self, owner: Arc<dyn FileOwner>) -> Self {
        self.0.insert(owner.owner_type(), owner);
        self
    }

    /// Asks the owning module; nobody registered = refused.
    pub(crate) async fn authorize(
        &self,
        tx: &mut TenantTx,
        caller: &Caller<'_>,
        owner_type: &str,
        owner_id: Uuid,
        action: FileAction,
    ) -> Result<(), AppError> {
        match self.0.get(owner_type) {
            Some(owner) => owner.authorize(tx, caller, owner_id, action).await,
            None => {
                tracing::warn!("access to a file refused: no module owns this record type");
                Err(AccessDenied.into())
            }
        }
    }

    /// The same question about a file the caller named by its id: "not allowed" and "does not
    /// exist" must look the same.
    pub(crate) async fn authorize_existing(
        &self,
        tx: &mut TenantTx,
        caller: &Caller<'_>,
        owner_type: &str,
        owner_id: Uuid,
        action: FileAction,
    ) -> Result<(), AppError> {
        self.authorize(tx, caller, owner_type, owner_id, action)
            .await
            .map_err(|error| match error.code {
                ErrorCode::Forbidden => AppError::not_found(),
                _ => error,
            })
    }
}

impl std::fmt::Debug for Owners {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_set().entries(self.0.keys()).finish()
    }
}
