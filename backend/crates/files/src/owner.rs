//! The port to the module that owns the record a file belongs to. `files` is layer 1 and knows no
//! module above it: the api registers one [`FileOwner`] per `owner_type`.
//!
//! One type belongs to `files` itself: [`UNSENT`], a file sent before its record exists (T-0208).

use std::collections::HashMap;
use std::sync::Arc;

use access::{AccessDenied, Caller, Permission};
use db::TenantTx;
use kernel::{AppError, ErrorCode};
use uuid::Uuid;

/// The `owner_type` of a file whose record does not exist yet: the paper of a request that is still
/// being written. `owner_id` is an id the screen chose for it. Only the person who sent the file sees
/// it. [`crate::lifecycle::set_of_record`] moves it to the record; a file nobody claims is removed
/// after 24 hours.
pub const UNSENT: &str = "unsent";

/// What the caller wants to do with a file of the record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FileAction {
    /// Add a file to the record.
    Attach,
    /// See that the file exists, and open it.
    Open,
    /// Remove the file (or replace it).
    Remove,
    /// Have a file checked again whose check could not be done.
    CheckAgain,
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
pub struct Owners {
    by_type: HashMap<&'static str, Arc<dyn FileOwner>>,
    /// Who may send a file before its record exists: whoever holds one of these. Empty = nobody.
    unsent_rights: Vec<Permission>,
}

impl Owners {
    pub fn none() -> Self {
        Owners::default()
    }

    /// The last registration of a type wins.
    #[must_use]
    pub fn with(mut self, owner: Arc<dyn FileOwner>) -> Self {
        self.by_type.insert(owner.owner_type(), owner);
        self
    }

    /// Lets the holders of one of `rights` (at any scope) send files before the record exists
    /// ([`UNSENT`]): the rights to send the requests that take files.
    #[must_use]
    pub fn with_unsent(mut self, rights: &[Permission]) -> Self {
        self.unsent_rights.extend_from_slice(rights);
        self
    }

    /// Asks the owning module; nobody registered = refused. For [`UNSENT`] this answers only for the
    /// kind: the service shows each person his own files alone.
    pub(crate) async fn authorize(
        &self,
        tx: &mut TenantTx,
        caller: &Caller<'_>,
        owner_type: &str,
        owner_id: Uuid,
        action: FileAction,
    ) -> Result<(), AppError> {
        if owner_type == UNSENT {
            return self.authorize_unsent(tx, caller, action).await;
        }
        match self.by_type.get(owner_type) {
            Some(owner) => owner.authorize(tx, caller, owner_id, action).await,
            None => {
                tracing::warn!("access to a file refused: no module owns this record type");
                Err(AccessDenied.into())
            }
        }
    }

    async fn authorize_unsent(
        &self,
        tx: &mut TenantTx,
        caller: &Caller<'_>,
        action: FileAction,
    ) -> Result<(), AppError> {
        if self.unsent_rights.is_empty() {
            return Err(AccessDenied.into());
        }
        // What he sent before a right was taken away stays his to see and to remove.
        if action != FileAction::Attach {
            return Ok(());
        }
        for right in &self.unsent_rights {
            match caller.grants(tx, *right).await {
                Ok(_) => return Ok(()),
                Err(error) if error.code == ErrorCode::Forbidden => {}
                Err(error) => return Err(error),
            }
        }
        Err(AccessDenied.into())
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
        f.debug_set().entries(self.by_type.keys()).finish()
    }
}
