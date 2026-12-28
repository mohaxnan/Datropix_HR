//! Layer 3 module `letters` (architecture/module-boundaries.md; card T-0123, migration 0023): HR
//! letters and documents.
//!
//! - [`templates`] — the company's wording of each letter type in Arabic and English: plain text
//!   with `{{placeholders}}`, seeded from built-in defaults on first use, editable by HR;
//! - [`letters`] — request a letter (the row + its approvals request in ONE transaction), read,
//!   list, download the PDF, revoke;
//! - [`render`] — the letter's data (people facts, legal entity, pay) → filled text → the Typst
//!   layout (`documents` crate) → PDF with a verification code + QR code;
//! - [`decision`] — the worker job that applies an approval decision: APPROVED renders and stores
//!   the PDF (ISSUED), REJECTED / CANCELLED close the request;
//! - [`verify`] — the public check of a printed letter (validity + type + issue date only);
//! - [`kinds`] — the letter kinds (the five built-in ones and the company's own) and the immutable
//!   versions of their wording (card T-0176 S1, migration 0121);
//! - [`catalog`] — the merge fields of a company letter with their class and date forms;
//! - [`preview`] — the PDF of a wording before it is saved, for an invented employee;
//! - [`answers`] — the answers given with a request to the questions of its kind (T-0176 S2);
//! - [`numbering`] — the company letter numbers, taken when a letter is issued (migration 0122);
//! - [`classes`] — who besides the employee may open a letter that prints pay (or ID / personal
//!   data): the matching right on the employee, otherwise 404 and hidden from lists.
//!
//! Every API service opens the caller's tenant transaction, checks its permission FIRST (scoped on
//! the employee through the people directory), and audits every write in the same transaction.

pub mod answers;
pub mod catalog;
pub mod classes;
pub mod decision;
pub mod kinds;
#[allow(clippy::module_inception)]
pub mod letters;
pub mod numbering;
pub mod preview;
pub mod render;
pub mod templates;
pub mod verify;

use std::sync::Arc;

use access::{Caller, DefaultRole, Permission, PermissionDef, Target};
use approvals::Approvals;
use approvals::chain::{OnTimeout, StepActor, StepSpec};
use approvals::config::BuiltinType;
use chrono::NaiveDate;
use db::{Database, DbError, TenantTx};
use kernel::{AppError, Clock, FieldError};
use people::directory::{EmployeeFacts, PeopleDirectory};
use serde::{Deserialize, Serialize};

/// View HR letters of people in scope and download issued ones.
pub const LETTER_READ: Permission = Permission::new("letters.letter.read");
/// Request an HR letter for oneself.
pub const LETTER_REQUEST: Permission = Permission::new("letters.letter.request");
/// Request an HR letter for another employee in scope.
pub const LETTER_REQUEST_ON_BEHALF: Permission =
    Permission::new("letters.letter.request_on_behalf");
/// Revoke an issued HR letter.
pub const LETTER_REVOKE: Permission = Permission::new("letters.letter.revoke");
/// Issue an approved HR letter again after a failed issue.
pub const LETTER_REISSUE: Permission = Permission::new("letters.letter.reissue");
/// View the letter templates.
pub const TEMPLATE_READ: Permission = Permission::new("letters.template.read");
/// Edit the letter templates.
pub const TEMPLATE_MANAGE: Permission = Permission::new("letters.template.manage");

const EVERYONE: &[DefaultRole] = &[
    DefaultRole::HrAdmin,
    DefaultRole::HrOfficer,
    DefaultRole::Manager,
    DefaultRole::Employee,
];

/// Every permission this crate checks, with its default roles (OWNER holds every permission). The
/// descriptions equal the catalog rows of migrations 0023 and 0122.
pub const PERMISSIONS: &[PermissionDef] = &[
    PermissionDef {
        permission: LETTER_READ,
        description: "View HR letters of people in scope and download issued ones",
        roles: EVERYONE,
    },
    PermissionDef {
        permission: LETTER_REQUEST,
        description: "Request an HR letter for oneself",
        roles: EVERYONE,
    },
    PermissionDef {
        permission: LETTER_REQUEST_ON_BEHALF,
        description: "Request an HR letter for another employee in scope",
        roles: &[DefaultRole::HrAdmin, DefaultRole::HrOfficer],
    },
    PermissionDef {
        permission: LETTER_REVOKE,
        description: "Revoke an issued HR letter",
        roles: &[DefaultRole::HrAdmin],
    },
    PermissionDef {
        permission: LETTER_REISSUE,
        description: "Issue an approved HR letter again after a failed issue",
        roles: &[DefaultRole::HrAdmin, DefaultRole::HrOfficer],
    },
    PermissionDef {
        permission: TEMPLATE_READ,
        description: "View the HR letter templates",
        roles: &[DefaultRole::HrAdmin, DefaultRole::HrOfficer],
    },
    PermissionDef {
        permission: TEMPLATE_MANAGE,
        description: "Edit the HR letter templates",
        roles: &[DefaultRole::HrAdmin],
    },
];

/// The approvals request type of HR letters.
pub const APPROVAL_TYPE_CODE: &str = "letter";
/// The module name in the approvals events.
pub const MODULE: &str = "letters";

/// The built-in approvals type with the default chain: the HR administrator (2 days, then
/// escalate). Companies can change the chain in the approvals settings (card T-0123 D5).
pub fn approval_type() -> BuiltinType {
    BuiltinType {
        code: APPROVAL_TYPE_CODE,
        module: MODULE,
        name_ar: "طلب خطاب",
        name_en: "HR letter",
        default_steps: vec![StepSpec {
            actor: StepActor::Role,
            membership_id: None,
            role_code: Some(DefaultRole::HrAdmin.code().to_owned()),
            manager_level: None,
            sla_days: 2,
            on_timeout: OnTimeout::Escalate,
            if_no_actor: None,
            reassign_to_membership_id: None,
        }],
    }
}

/// The letter types (wire value = DB value).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LetterType {
    /// Salary certificate (تعريف بالراتب).
    SalaryCertificate,
    /// Experience letter (شهادة خبرة).
    Experience,
    /// No-objection letter (خطاب عدم ممانعة).
    Noc,
    /// Letter to an embassy (خطاب لسفارة).
    Embassy,
    /// Salary transfer letter to a bank (خطاب تحويل راتب).
    SalaryTransfer,
}

impl LetterType {
    pub const ALL: [LetterType; 5] = [
        LetterType::SalaryCertificate,
        LetterType::Experience,
        LetterType::Noc,
        LetterType::Embassy,
        LetterType::SalaryTransfer,
    ];

    pub const fn db_value(self) -> &'static str {
        match self {
            LetterType::SalaryCertificate => "SALARY_CERTIFICATE",
            LetterType::Experience => "EXPERIENCE",
            LetterType::Noc => "NOC",
            LetterType::Embassy => "EMBASSY",
            LetterType::SalaryTransfer => "SALARY_TRANSFER",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        LetterType::ALL
            .into_iter()
            .find(|letter_type| letter_type.db_value() == value)
    }

    /// The letter prints the salary: the employee needs a contract.
    pub const fn shows_salary(self) -> bool {
        matches!(
            self,
            LetterType::SalaryCertificate | LetterType::Embassy | LetterType::SalaryTransfer
        )
    }

    /// The request must name the addressee (the embassy, the bank).
    pub const fn needs_addressee(self) -> bool {
        matches!(self, LetterType::Embassy | LetterType::SalaryTransfer)
    }

    /// The request must state the purpose (what the company does not object to).
    pub const fn needs_purpose(self) -> bool {
        matches!(self, LetterType::Noc)
    }
}

/// The language variant of a letter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Language {
    Ar,
    En,
}

impl Language {
    pub const ALL: [Language; 2] = [Language::Ar, Language::En];

    pub const fn db_value(self) -> &'static str {
        match self {
            Language::Ar => "AR",
            Language::En => "EN",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        match value {
            "AR" => Some(Language::Ar),
            "EN" => Some(Language::En),
            _ => None,
        }
    }
}

/// The module: database, the approvals engine (with the people directory) and the clock.
#[derive(Clone)]
pub struct Letters {
    pub database: Database,
    pub approvals: Approvals,
}

impl Letters {
    pub fn new(database: Database, clock: Arc<dyn Clock>) -> Self {
        Letters {
            approvals: Approvals::new(database.clone(), Arc::new(PeopleDirectory), clock),
            database,
        }
    }

    /// Today in Saudi Arabia.
    pub fn today(&self) -> NaiveDate {
        approvals::saudi_date(self.approvals.clock.now())
    }
}

/// Seeds the approvals type `letter` with its default chain, the default templates, the five
/// built-in kinds and version 1 of their wording the first time letters are used. Runs in the caller's transaction; concurrent first uses are safe (ON
/// CONFLICT).
pub async fn ensure_setup(tx: &mut TenantTx) -> Result<(), AppError> {
    approvals::config::ensure_builtin_type(tx, &approval_type()).await?;
    templates::ensure_defaults(tx).await?;
    kinds::ensure_builtin(tx).await
}

/// Permission `permission` on `employee_id`: 403 when the caller holds it nowhere (no hint whether
/// the employee exists), then 404 for an unknown employee, then 403 when out of scope.
pub(crate) async fn require_on_employee(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    permission: Permission,
    employee_id: uuid::Uuid,
) -> Result<EmployeeFacts, AppError> {
    caller.grants(tx, permission).await?;
    let facts = people::directory::employee_facts(tx, employee_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    let subject = people::directory::subject_of_employee(tx, employee_id)
        .await?
        .ok_or_else(AppError::internal)?;
    caller
        .require_for(tx, permission, &Target::Subject(subject))
        .await?;
    Ok(facts)
}

/// Logs a failed statement by SQLSTATE only (never values) and maps it to the API error.
pub(crate) fn query_failed(what: &'static str) -> impl FnOnce(sqlx::Error) -> AppError {
    move |error| {
        let error = DbError::from(error);
        tracing::error!(
            sqlstate = error.sqlstate().as_deref().unwrap_or("none"),
            what,
            "letters statement failed"
        );
        AppError::from(error)
    }
}

pub(crate) fn field_error(field: impl Into<String>, code: &str) -> FieldError {
    FieldError {
        field: field.into(),
        code: code.to_owned(),
    }
}

pub(crate) fn invalid(field: &str, code: &str) -> AppError {
    AppError::validation(vec![field_error(field, code)])
}

/// 409 with one field code.
pub(crate) fn conflict(message: &str, field: &str, code: &str) -> AppError {
    AppError {
        code: kernel::ErrorCode::Conflict,
        message: message.to_owned(),
        details: vec![field_error(field, code)],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permissions_are_well_formed() {
        let registry = access::Registry::new(&[PERMISSIONS]);
        assert_eq!(registry.problems(), Vec::<String>::new());
        assert!(
            PERMISSIONS
                .iter()
                .all(|def| def.permission.module() == "letters")
        );
    }

    #[test]
    fn the_default_chain_is_valid() {
        assert!(approvals::chain::validate_steps(&approval_type().default_steps).is_ok());
    }

    #[test]
    fn wire_values_round_trip() {
        for letter_type in LetterType::ALL {
            assert_eq!(
                LetterType::from_db(letter_type.db_value()),
                Some(letter_type)
            );
            assert_eq!(
                serde_json::to_value(letter_type).unwrap(),
                serde_json::json!(letter_type.db_value())
            );
        }
        for language in Language::ALL {
            assert_eq!(Language::from_db(language.db_value()), Some(language));
            assert_eq!(
                serde_json::to_value(language).unwrap(),
                serde_json::json!(language.db_value())
            );
        }
    }
}
