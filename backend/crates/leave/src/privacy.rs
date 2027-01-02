//! Who sees the real type of a private leave (T-0247, T-0178 R8). A leave of a private type (Iddah, newborn care,
//! dialysis, a company type marked private) shows as code `private` ("Leave") to every reader outside its
//! circle: the employee herself, and the holders of `leave.paper.open` with her in scope (the circle of the paper,
//! [`crate::paper`]).
//!
//! - A code is private when ANY version of it is (`leave_types.private`), read from the data, never from a list:
//!   safer than the version in force, and a company's own private type needs no change here.
//! - [`PrivateLeave::load`] reads the private codes once per request; [`PrivateLeave::sees`] checks the circle once
//!   per employee (cached), and only for an employee with a leave of a private type.
//! - Applied at the read edge, after the scope filter and before the answer is made. What is stored, the audit log
//!   and what payroll reads keep the real code.

use std::collections::{BTreeSet, HashMap};

use access::Caller;
use attendance::LeaveMask;
use db::TenantTx;
use kernel::AppError;
use uuid::Uuid;

use crate::law::codes;
use crate::{PAPER_OPEN, holds_on, query_failed};

/// The name of [`codes::PRIVATE`] in a file the server writes (a report, a printed request).
pub const NAME_AR: &str = "إجازة";
pub const NAME_EN: &str = "Leave";

/// The leave type codes of the caller's company with a private version.
pub async fn private_codes(tx: &mut TenantTx) -> Result<BTreeSet<String>, AppError> {
    let codes: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT code FROM leave_types WHERE tenant_id = $1 AND private",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the private leave types"))?;
    Ok(codes.into_iter().collect())
}

/// One reader's view of the leave types, for one request.
#[derive(Debug)]
pub struct PrivateLeave {
    private: BTreeSet<String>,
    /// The caller's own employee, read on the first private leave.
    own: Option<Option<Uuid>>,
    /// The caller holds `leave.paper.open` company-wide, read when first asked.
    everyone: Option<bool>,
    sees: HashMap<Uuid, bool>,
}

impl PrivateLeave {
    /// Reads the private codes of the caller's company (one query).
    pub async fn load(tx: &mut TenantTx) -> Result<Self, AppError> {
        Ok(PrivateLeave {
            private: private_codes(tx).await?,
            own: None,
            everyone: None,
            sees: HashMap::new(),
        })
    }

    /// Some version of `code` is private.
    pub fn is_private(&self, code: &str) -> bool {
        self.private.contains(code)
    }

    /// The caller is in the circle of `employee`: she herself, or a holder of `leave.paper.open` with her in scope.
    pub async fn sees(
        &mut self,
        tx: &mut TenantTx,
        caller: &Caller<'_>,
        employee: Uuid,
    ) -> Result<bool, AppError> {
        if let Some(sees) = self.sees.get(&employee) {
            return Ok(*sees);
        }
        let own = match self.own {
            Some(own) => own,
            None => {
                let own =
                    people::directory::employee_of_membership(tx, caller.principal.membership_id)
                        .await?;
                self.own = Some(own);
                own
            }
        };
        // Checked on the employee, never by the company-wide grant alone: an employee of another company is not
        // found (404), so never in the circle.
        let sees = own == Some(employee) || holds_on(tx, caller, PAPER_OPEN, employee).await?;
        self.sees.insert(employee, sees);
        Ok(sees)
    }

    /// The caller holds `leave.paper.open` for the whole company: the circle of everyone (the totals of a report).
    pub async fn sees_everyone(
        &mut self,
        tx: &mut TenantTx,
        caller: &Caller<'_>,
    ) -> Result<bool, AppError> {
        if let Some(everyone) = self.everyone {
            return Ok(everyone);
        }
        // As `Caller::grants`: a check in another tenant's transaction is a bug, never an answer.
        if tx.tenant() != caller.principal.tenant {
            return Err(AppError::internal());
        }
        let everyone = caller
            .access
            .grants(tx, &caller.principal, PAPER_OPEN)
            .await?
            .has_all();
        self.everyone = Some(everyone);
        Ok(everyone)
    }

    /// The caller may see a leave of `employee` of type `code`: not private, or in the circle.
    pub async fn shows(
        &mut self,
        tx: &mut TenantTx,
        caller: &Caller<'_>,
        employee: Uuid,
        code: &str,
    ) -> Result<bool, AppError> {
        Ok(!self.is_private(code) || self.sees(tx, caller, employee).await?)
    }

    /// The code the caller sees for a leave of `employee` of type `code`.
    pub async fn shown<'c>(
        &mut self,
        tx: &mut TenantTx,
        caller: &Caller<'_>,
        employee: Uuid,
        code: &'c str,
    ) -> Result<&'c str, AppError> {
        Ok(if self.shows(tx, caller, employee, code).await? {
            code
        } else {
            codes::PRIVATE
        })
    }

    /// The mask of the attendance port for the leaves `leaves` (employee, code).
    pub async fn mask(
        &mut self,
        tx: &mut TenantTx,
        caller: &Caller<'_>,
        leaves: &[(Uuid, String)],
    ) -> Result<LeaveMask, AppError> {
        let mut hidden = Vec::new();
        for (employee, code) in leaves {
            if !self.shows(tx, caller, *employee, code).await? {
                hidden.push((*employee, code.clone()));
            }
        }
        Ok(LeaveMask::hiding(hidden))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_attendance_mask_uses_the_same_code() {
        assert_eq!(LeaveMask::PRIVATE, codes::PRIVATE);
    }

    /// D5 (T-0247): the notices of this module are LEAVE_CANCELLED, with the first day only, and the two of a changed leave
    /// (T-0153), with a day and what happened (a kind of change or why it was not applied). A new notice, or a parameter more, must be looked at for the type before this test is changed.
    #[test]
    fn no_notice_of_this_module_carries_a_type() {
        let sources = [
            include_str!("absences.rs"),
            include_str!("balances.rs"),
            include_str!("calendar.rs"),
            include_str!("cancel.rs"),
            include_str!("change_decision.rs"),
            include_str!("changes.rs"),
            include_str!("decision.rs"),
            include_str!("demo.rs"),
            include_str!("events.rs"),
            include_str!("holidays.rs"),
            include_str!("law.rs"),
            include_str!("lib.rs"),
            include_str!("paper.rs"),
            include_str!("payroll.rs"),
            include_str!("reporting.rs"),
            include_str!("requests.rs"),
            include_str!("returns.rs"),
            include_str!("tiers.rs"),
            include_str!("types.rs"),
        ];
        let kinds: BTreeSet<&str> = sources
            .iter()
            .flat_map(|source| source.split("NotificationKind::").skip(1))
            .map(|rest| {
                rest.split(|c: char| !c.is_ascii_alphanumeric())
                    .next()
                    .unwrap_or_default()
            })
            .collect();
        assert_eq!(
            kinds,
            BTreeSet::from(["LeaveCancelled", "LeaveChangeNotApplied", "LeaveChanged"])
        );
        let given: Vec<&str> = include_str!("change_decision.rs")
            .split(".with(NotificationParams {")
            .skip(1)
            .flat_map(|rest| rest.split("..NotificationParams").next().unwrap().lines())
            .filter_map(|line| line.trim().split_once(": ").map(|(field, _)| field))
            .collect();
        assert_eq!(given, ["due_date", "state", "due_date", "state"]);
        let cancel = include_str!("cancel.rs");
        let tell = &cancel[cancel.find("async fn tell(").unwrap()..];
        let params = &tell[tell.find("NotificationParams {").unwrap()
            ..tell.find("..NotificationParams::default()").unwrap()];
        assert_eq!(
            params.split_whitespace().collect::<Vec<_>>(),
            [
                "NotificationParams",
                "{",
                "due_date:",
                "Some(request.start_date),"
            ]
        );
    }

    #[test]
    fn a_code_is_private_when_listed() {
        let view = PrivateLeave {
            private: BTreeSet::from(["iddah".to_owned()]),
            own: None,
            everyone: None,
            sees: HashMap::new(),
        };
        assert!(view.is_private("iddah"));
        assert!(!view.is_private("annual"));
    }
}
