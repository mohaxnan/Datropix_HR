//! Employees: list (search + filters + keyset paging), get, create, replace, deactivate.
//!
//! Identity numbers and the IBAN are sealed per row (the row id is part of the encryption binding),
//! so create inserts the row first and writes the ciphertext in the same transaction. Search by a
//! 10-digit number matches national ID / iqama exactly through the blind index. Audit values and
//! history never contain these numbers: the audit records only WHICH of them changed.

use std::collections::HashSet;

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, PageInfo, PageRequest, RecordedDate, Timestamp};
use secrets::Keyring;
use serde::{Deserialize, Serialize};
use sqlx::Row;
use uuid::Uuid;

use crate::common::{
    Check, compact_upper, date_parts, decode_cursor, encode_cursor, field_error, is_code,
    is_country, is_iqama, is_mobile, is_national_id, is_passport, is_saudi_iban, like_pattern,
    page_of, present, query_failed, recorded, today, trimmed, write_failed,
};
use crate::contracts::ContractType;
use crate::crypto::{self, IBAN, IQAMA, NATIONAL_ID, PASSPORT, Sealed};
use crate::custom_fields::{
    CheckedList, CustomFieldCategory, EmployeeCustomValue, ListQuery, Rights,
};
use crate::employee_list::{
    ColumnNeed, DEFAULT_EXPIRY_DAYS, DocumentExpiry, EmployeeColumn, EmployeeCounts, EmployeeSort,
    EmploymentState, ExpiryDocument, MAX_EXPIRY_DAYS, NEW_DAYS, PaymentDetails, UserAccount,
};
use crate::employment_changes::{EmploymentPlacement, placement_of};
use crate::events::{self, EmploymentEventType, FieldChange, change};
use crate::groups;
use crate::home::PERSONAL_EMAIL;
use crate::insights::{EmployeeScope, scope_of};
use crate::payroll_details::{mask, unmask};
use crate::service_dates::{self, ServiceDates, ServiceDaysChanged};
use crate::{Ctx, EMPLOYEE_READ, EMPLOYEE_WRITE};

pub const EMPLOYEE_CREATE: Action = Action::new("people.employee.create");
pub const EMPLOYEE_UPDATE: Action = Action::new("people.employee.update");
pub const EMPLOYEE_DEACTIVATE: Action = Action::new("people.employee.deactivate");
const ENTITY_TYPE: &str = "employee";
/// Constraint-name fragment → API field (unique keys and foreign keys).
const FIELDS: &[(&str, &str)] = &[
    ("employee_code", "employee_code"),
    ("national_id", "national_id"),
    ("iqama_number", "iqama_number"),
    ("legal_entity_id", "legal_entity_id"),
    ("org_unit_id", "org_unit_id"),
    ("position_id", "position_id"),
    ("manager_id", "manager_id"),
    ("business_unit", "business_unit_id"),
    ("grade", "grade_id"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EmployeeStatus {
    Active,
    Inactive,
}

impl EmployeeStatus {
    pub(crate) fn db_value(self) -> &'static str {
        match self {
            EmployeeStatus::Active => "ACTIVE",
            EmployeeStatus::Inactive => "INACTIVE",
        }
    }

    pub(crate) fn from_db(value: &str) -> Self {
        if value == "INACTIVE" {
            EmployeeStatus::Inactive
        } else {
            EmployeeStatus::Active
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Gender {
    Male,
    Female,
}

impl Gender {
    pub(crate) fn db_value(self) -> &'static str {
        match self {
            Gender::Male => "MALE",
            Gender::Female => "FEMALE",
        }
    }

    fn from_db(value: &str) -> Self {
        if value == "FEMALE" {
            Gender::Female
        } else {
            Gender::Male
        }
    }
}

/// The writable fields of an employee (create and full replace). Status changes only through
/// deactivate. Optional fields may be omitted or null; an empty string is invalid.
///
/// Unit, position, manager, business unit and grade are set on creation (the work location only
/// afterwards) and then move with an employment change only. When an employee is replaced, a field
/// left out or sent with its present value stays; another value, null included, is 409
/// `USE_EMPLOYMENT_CHANGE` on that field and nothing is saved.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct EmployeeInput {
    /// Display code, unique within the company: letters, digits, `_`, `-` (1–30).
    #[cfg_attr(feature = "openapi", schema(pattern = r"^[A-Za-z0-9_-]{1,30}$"))]
    pub employee_code: String,
    /// 1–100 characters.
    pub first_name_ar: String,
    pub second_name_ar: Option<String>,
    pub third_name_ar: Option<String>,
    /// 1–100 characters.
    pub family_name_ar: String,
    /// 1–100 characters.
    pub first_name_en: String,
    pub second_name_en: Option<String>,
    pub third_name_en: Option<String>,
    /// 1–100 characters.
    pub family_name_en: String,
    /// Saudi national ID: 10 digits starting with 1. Unique within the company. Stored encrypted. On update, the
    /// masked value of a read sent back unchanged keeps the stored number (T-0116 q818-1); null clears it.
    #[cfg_attr(feature = "openapi", schema(pattern = r"^(1[0-9]{9}|\*{6}[0-9]{4})$"))]
    pub national_id: Option<String>,
    /// Iqama number: 10 digits starting with 2. Unique within the company. Stored encrypted. On update, the masked
    /// value of a read sent back unchanged keeps the stored number; null clears it.
    #[cfg_attr(feature = "openapi", schema(pattern = r"^(2[0-9]{9}|\*{6}[0-9]{4})$"))]
    pub iqama_number: Option<String>,
    /// Passport number, 5–20 letters/digits (stored upper case, encrypted). On update, the masked value of a read
    /// sent back unchanged keeps the stored number; null clears it.
    pub passport_number: Option<String>,
    /// Saudi IBAN `SA` + 22 digits (spaces allowed on input). Stored encrypted. On update, the masked value of a
    /// read sent back unchanged keeps the stored IBAN; null clears it.
    pub iban: Option<String>,
    /// ISO 3166-1 alpha-3 code, e.g. `SAU`.
    #[cfg_attr(feature = "openapi", schema(pattern = r"^[A-Z]{3}$"))]
    pub nationality: String,
    pub gender: Gender,
    pub birth_date: Option<RecordedDate>,
    /// 8–15 digits, optional leading `+`.
    #[cfg_attr(feature = "openapi", schema(pattern = r"^\+?[0-9]{8,15}$"))]
    pub mobile: Option<String>,
    pub hire_date: CivilDate,
    /// The ONE legal entity that employs the person.
    pub legal_entity_id: Uuid,
    #[cfg_attr(feature = "openapi", schema(value_type = Option<Uuid>))]
    #[serde(default, deserialize_with = "present")]
    pub org_unit_id: Option<Option<Uuid>>,
    #[cfg_attr(feature = "openapi", schema(value_type = Option<Uuid>))]
    #[serde(default, deserialize_with = "present")]
    pub position_id: Option<Option<Uuid>>,
    /// The direct manager (another employee of the company).
    #[cfg_attr(feature = "openapi", schema(value_type = Option<Uuid>))]
    #[serde(default, deserialize_with = "present")]
    pub manager_id: Option<Option<Uuid>>,
    /// Not on creation: a value there is 409 `USE_EMPLOYMENT_CHANGE`.
    #[cfg_attr(feature = "openapi", schema(value_type = Option<Uuid>))]
    #[serde(default, deserialize_with = "present")]
    pub work_location_id: Option<Option<Uuid>>,
    /// One of the company's business units that is switched on (T-0249).
    #[cfg_attr(feature = "openapi", schema(value_type = Option<Uuid>))]
    #[serde(default, deserialize_with = "present")]
    pub business_unit_id: Option<Option<Uuid>>,
    /// One of the company's grades that is switched on (T-0249).
    #[cfg_attr(feature = "openapi", schema(value_type = Option<Uuid>))]
    #[serde(default, deserialize_with = "present")]
    pub grade_id: Option<Option<Uuid>>,
}

/// An employee with every field (identity numbers and IBAN masked to their last 4, T-0116 s818-1 / q818-1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Employee {
    pub id: Uuid,
    pub employee_code: String,
    /// First + second + third + family name (Arabic).
    pub full_name_ar: String,
    pub full_name_en: String,
    pub first_name_ar: String,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub second_name_ar: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub third_name_ar: Option<String>,
    pub family_name_ar: String,
    pub first_name_en: String,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub second_name_en: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub third_name_en: Option<String>,
    pub family_name_en: String,
    /// Masked: `*` for every character but the last 4 (T-0116 q818-1). The whole number:
    /// `POST /v1/people/employees/{id}/identity-numbers/reveal` (own right, audited).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub national_id: Option<String>,
    /// Masked like `national_id`.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub iqama_number: Option<String>,
    /// Masked like `national_id`.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub passport_number: Option<String>,
    /// Masked: `*` for every character but the last 4 (T-0116 s818-1). The whole number:
    /// `POST /v1/people/employees/{id}/payroll-details/reveal` (own right, audited).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub iban: Option<String>,
    pub nationality: String,
    pub gender: Gender,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub birth_date: Option<RecordedDate>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub mobile: Option<String>,
    pub status: EmployeeStatus,
    pub hire_date: CivilDate,
    /// Last working day; set by deactivate (null while ACTIVE).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub end_date: Option<CivilDate>,
    pub legal_entity_id: Uuid,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub org_unit_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub position_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub manager_id: Option<Uuid>,
    /// T-0249. Always sent (not required in the contract so that older clients and mocks stay valid).
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub business_unit_id: Option<Uuid>,
    /// T-0249. Always sent (see `business_unit_id`).
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub grade_id: Option<Uuid>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// An employee as listed (no identity numbers, no IBAN, no pay), with the display names of where he is
/// placed and the dates of his latest contract. The last fields are always sent (T-0210).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EmployeeSummary {
    pub id: Uuid,
    pub employee_code: String,
    pub full_name_ar: String,
    pub full_name_en: String,
    pub status: EmployeeStatus,
    pub nationality: String,
    pub gender: Gender,
    pub hire_date: CivilDate,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub end_date: Option<CivilDate>,
    pub legal_entity_id: Uuid,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub org_unit_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub org_unit_name_ar: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub org_unit_name_en: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub position_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub position_title_ar: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub position_title_en: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub manager_id: Option<Uuid>,
    pub manager_name_ar: Option<String>,
    pub manager_name_en: Option<String>,
    pub work_location_id: Option<Uuid>,
    pub work_location_name_ar: Option<String>,
    pub work_location_name_en: Option<String>,
    pub work_email: Option<String>,
    /// Of the latest contract; null without one.
    pub contract_type: Option<ContractType>,
    /// The end of the latest contract; null for an open-ended one or without a contract.
    pub contract_end_date: Option<CivilDate>,
    /// The values of the company's own fields asked for with `custom_columns`, in that order; empty
    /// otherwise. Always sent (not required in the contract so that older clients stay valid, T-0238).
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub custom_values: Vec<EmployeeCustomValue>,
    // T-0239: the fields below are always sent (not required in the contract so that older clients
    // and hand-built web mocks stay valid). Those marked "on request" are null unless their column
    // was asked for with `columns` (and the reader holds its right; 403 otherwise).
    /// What the dates say today (Saudi time): ACTIVE or TERMINATED, and on top of ACTIVE any of NEW,
    /// PROBATION, NOTICE.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub employment_states: Vec<EmploymentState>,
    /// Of the latest contract.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub probation_end_date: Option<CivilDate>,
    /// The latest expiry of a national ID / iqama on file.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub id_expiry_date: Option<CivilDate>,
    /// The latest expiry of a passport on file.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub passport_expiry_date: Option<CivilDate>,
    /// An IBAN is on file.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub has_iban: bool,
    /// Linked to a user of the system (has signed in at least once).
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub has_user_account: bool,
    /// On request (`ID_NUMBER`, company-wide `people.employee.read`): national ID, else iqama, masked to its last 4
    /// (T-0116 q818-1).
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub id_number: Option<String>,
    /// On request (`PASSPORT_NUMBER`, company-wide `people.employee.read`), masked to its last 4.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub passport_number: Option<String>,
    /// On request (`LEAVING_REASON`, company-wide `people.employee.read`): of the latest end of
    /// service recorded.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub leaving_reason: Option<String>,
    /// On request (`MOBILE`, `people.personal.read`).
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub mobile: Option<String>,
    /// On request (`PERSONAL_EMAIL`, `people.personal.read`).
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub personal_email: Option<String>,
    /// On request (`BIRTH_DATE`, `people.personal.read`).
    #[cfg_attr(feature = "openapi", schema(required = false))]
    /// The same shape as the employee file's `birth_date` (civil date + Hijri as written).
    pub birth_date: Option<RecordedDate>,
    // T-0249: always sent (not required in the contract so that older clients and mocks stay valid).
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub business_unit_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub business_unit_name_ar: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub business_unit_name_en: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub grade_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub grade_name_ar: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub grade_name_en: Option<String>,
    // T-0249 S2: the area of his work location; always sent (not required, as above).
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub area_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub area_name_ar: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub area_name_en: Option<String>,
}

/// A page of employees, by employee code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EmployeePage {
    pub items: Vec<EmployeeSummary>,
    pub page: PageInfo,
    /// True when the reader may read only some employees: the others are left out (T-0239).
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub limited: bool,
}

/// List filters (all optional, combined with AND).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EmployeeFilter {
    /// Part of a name (ar/en) or employee code; a 10-digit national ID / iqama matches exactly.
    pub q: Option<String>,
    pub legal_entity_id: Option<Uuid>,
    /// The unit and every unit below it.
    pub org_unit_id: Option<Uuid>,
    pub status: Option<EmployeeStatus>,
    pub position_id: Option<Uuid>,
    /// Who reports directly to this employee.
    pub manager_id: Option<Uuid>,
    pub work_location_id: Option<Uuid>,
    /// ISO 3166-1 alpha-3.
    pub nationality: Option<String>,
    /// The latest contract ends on or after this day.
    pub contract_end_from: Option<CivilDate>,
    /// The latest contract ends on or before this day.
    pub contract_end_to: Option<CivilDate>,
    /// Conditions on the company's own fields, and which of them to send as columns (T-0238).
    pub custom: ListQuery,
    // T-0239 ------------------------------------------------------------------------------------
    /// What the dates say today ([`EmploymentState`]).
    pub employment_state: Option<EmploymentState>,
    /// Expired / expiring documents; with `expiry_document` only those of one kind.
    pub document_expiry: Option<DocumentExpiry>,
    pub expiry_document: Option<ExpiryDocument>,
    /// The window of EXPIRING and of the documents card: 1–365 days (default 30).
    pub expiry_within_days: Option<u32>,
    pub payment_details: Option<PaymentDetails>,
    /// Of the latest contract.
    pub contract_type: Option<ContractType>,
    pub hire_date_from: Option<CivilDate>,
    pub hire_date_to: Option<CivilDate>,
    /// Members of this employee group today (T-0172).
    pub group_id: Option<Uuid>,
    pub user_account: Option<UserAccount>,
    /// The columns to fill: those [`EmployeeColumn::on_request`] are null otherwise; each needs
    /// its right (403 otherwise).
    pub columns: Vec<EmployeeColumn>,
    /// The order (`None` = by employee code). Only for the list and its file; counts ignore it.
    pub sort: Option<EmployeeSort>,
    /// T-0249: employees of this business unit.
    pub business_unit_id: Option<Uuid>,
    /// T-0249: employees of this grade.
    pub grade_id: Option<Uuid>,
    /// T-0249 S2: employees whose work location is in this area.
    pub area_id: Option<Uuid>,
}

impl EmployeeFilter {
    /// The trimmed search text, `None` when it is empty; 400 for a filter that cannot be.
    fn checked(&self) -> Result<Option<&str>, AppError> {
        let q = self.q.as_deref().map(str::trim).filter(|q| !q.is_empty());
        let mut check = Check::default();
        if q.is_some_and(|q| q.chars().count() > 100) {
            check.fail("q", "INVALID_VALUE");
        }
        if self.nationality.as_deref().is_some_and(|n| !is_country(n)) {
            check.fail("nationality", "INVALID_FORMAT");
        }
        if let (Some(from), Some(to)) = (self.contract_end_from, self.contract_end_to)
            && from > to
        {
            check.fail("contract_end_from", "AFTER_TO");
        }
        if let (Some(from), Some(to)) = (self.hire_date_from, self.hire_date_to)
            && from > to
        {
            check.fail("hire_date_from", "AFTER_TO");
        }
        if self
            .expiry_within_days
            .is_some_and(|days| days == 0 || days > MAX_EXPIRY_DAYS)
        {
            check.fail("expiry_within_days", "INVALID_VALUE");
        }
        if self.expiry_document.is_some() && self.document_expiry.is_none() {
            check.fail("document_expiry", "REQUIRED");
        }
        check.finish()?;
        Ok(q)
    }

    /// 400 for a filter that cannot be (as the list answers it), without reading anything.
    pub fn validate(&self) -> Result<(), AppError> {
        self.checked().map(|_| ())
    }

    fn within_days(&self) -> i32 {
        i32::try_from(self.expiry_within_days.unwrap_or(DEFAULT_EXPIRY_DAYS)).unwrap_or(i32::MAX)
    }
}

/// Who reads the list: the employees he may read (`people.employee.read` at any scope; 403
/// without it) and which columns beyond the list he may see.
#[derive(Debug, Clone)]
pub struct ListReader {
    pub scope: EmployeeScope,
    pub rights: Rights,
}

impl ListReader {
    pub async fn of(caller: &Caller<'_>, tx: &mut TenantTx) -> Result<ListReader, AppError> {
        let grants = caller.grants(tx, EMPLOYEE_READ).await?;
        let scope = scope_of(tx, &caller.principal, &grants).await?;
        let rights = Rights::of(caller, tx).await?;
        Ok(ListReader { scope, rights })
    }

    /// A reader of every employee with every right (for tests of the query itself).
    pub const fn everything() -> ListReader {
        ListReader {
            scope: EmployeeScope::All,
            rights: Rights::everything(),
        }
    }

    /// The employees he may read are only some of them.
    pub fn limited(&self) -> bool {
        !self.scope.is_all()
    }

    /// 403 when one of `columns` needs a right he does not hold.
    pub fn check_columns(&self, columns: &[EmployeeColumn]) -> Result<(), AppError> {
        // Each refused column is named (`columns.<CODE>` NOT_ALLOWED), so the screen can drop just those.
        let refused: Vec<_> = columns
            .iter()
            .filter(|column| match column.need() {
                ColumnNeed::List => false,
                ColumnNeed::Personal => !self.rights.may_read(CustomFieldCategory::Personal),
                ColumnNeed::CompanyFile => self.limited(),
            })
            .map(|column| field_error(format!("columns.{}", column.code()), "NOT_ALLOWED"))
            .collect();
        if !refused.is_empty() {
            return Err(AppError {
                code: kernel::ErrorCode::Forbidden,
                message: "You do not have permission to see some of these columns.".to_owned(),
                details: refused,
            });
        }
        Ok(())
    }
}

/// The ids both lists allow (`None` = no limit).
fn both(a: Option<Vec<Uuid>>, b: Option<Vec<Uuid>>) -> Option<Vec<Uuid>> {
    match (a, b) {
        (None, other) | (other, None) => other,
        (Some(a), Some(b)) => {
            let b: HashSet<Uuid> = b.into_iter().collect();
            Some(a.into_iter().filter(|id| b.contains(id)).collect())
        }
    }
}

/// Body of deactivate.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct DeactivateInput {
    /// Last working day (not before the hire date).
    pub end_date: CivilDate,
    /// Optional reason, 1–200 characters (kept in the employment history).
    pub reason: Option<String>,
}

/// LIST_COLUMNS_READ: a page or file of the list showed personal or identity columns (T-0239).
pub const LIST_COLUMNS_READ: Action = Action::new("people.personal.list_view");

/// The filter part of the employee list (T-0239), shared by the list, its counts and its file: the
/// CTE `m` = the employees the filters find, with their derived states. Parameters:
/// $1 tenant · $2 search pattern · $3 blind indexes · $4 legal entity · $5 org unit (and below) ·
/// $6 status · $7 nationality · $8 position · $9 manager · $10 work location · $11/$12 contract end
/// from/to · $13 allowed ids (reach ∩ custom-field conditions ∩ group; NULL = all) · $14 today ·
/// $15 employment state · $16 document expiry · $17 expiry document · $18 window days ·
/// $19 payment details · $20 contract type · $21/$22 hire date from/to · $23 user account ·
/// $24 days a hire is NEW · $25 business unit · $26 grade · $27 area. Adding a filter = one line here and one
/// bind in [`bind_filter!`] (and the list's own parameters after them move up by one).
macro_rules! filtered {
    () => {
        "WITH f AS ( \
           SELECT e.id, e.employee_code, e.status, e.hire_date, e.end_date, e.membership_id, \
             (e.iban_enc IS NOT NULL) AS has_iban, \
             c.contract_type, c.end_date AS contract_end_date, c.probation_end_date, \
             di.expiry_date AS id_expiry_date, dp.expiry_date AS passport_expiry_date, \
             (e.status = 'ACTIVE' OR coalesce(e.end_date >= $14::date, false)) AS working \
           FROM employees e \
           LEFT JOIN LATERAL ( \
             SELECT contract_type, end_date, probation_end_date FROM contracts \
             WHERE tenant_id = e.tenant_id AND employee_id = e.id \
             ORDER BY start_date DESC, id DESC LIMIT 1) c ON true \
           LEFT JOIN LATERAL ( \
             SELECT expiry_date FROM identity_documents \
             WHERE tenant_id = e.tenant_id AND employee_id = e.id AND expiry_date IS NOT NULL \
               AND document_type IN ('NATIONAL_ID', 'IQAMA') \
             ORDER BY expiry_date DESC, id DESC LIMIT 1) di ON true \
           LEFT JOIN LATERAL ( \
             SELECT expiry_date FROM identity_documents \
             WHERE tenant_id = e.tenant_id AND employee_id = e.id AND expiry_date IS NOT NULL \
               AND document_type = 'PASSPORT' \
             ORDER BY expiry_date DESC, id DESC LIMIT 1) dp ON true \
           WHERE e.tenant_id = $1 \
             AND ($2::text IS NULL \
                  OR concat_ws(' ', e.first_name_ar, e.second_name_ar, e.third_name_ar, e.family_name_ar) ILIKE $2 \
                  OR concat_ws(' ', e.first_name_en, e.second_name_en, e.third_name_en, e.family_name_en) ILIKE $2 \
                  OR e.employee_code ILIKE $2 \
                  OR e.national_id_bidx = ANY ($3) OR e.iqama_number_bidx = ANY ($3)) \
             AND ($4::uuid IS NULL OR e.legal_entity_id = $4) \
             AND ($5::uuid IS NULL OR e.org_unit_id IN ( \
                  WITH RECURSIVE sub (id) AS ( \
                    SELECT id FROM org_units WHERE tenant_id = $1 AND id = $5 \
                    UNION ALL \
                    SELECT o.id FROM org_units o JOIN sub ON o.parent_id = sub.id WHERE o.tenant_id = $1) \
                  SELECT id FROM sub)) \
             AND ($6::text IS NULL OR e.status = $6) \
             AND ($7::text IS NULL OR e.nationality = $7) \
             AND ($8::uuid IS NULL OR e.position_id = $8) \
             AND ($9::uuid IS NULL OR e.manager_id = $9) \
             AND ($10::uuid IS NULL OR e.work_location_id = $10) \
             AND ($11::date IS NULL OR c.end_date >= $11) AND ($12::date IS NULL OR c.end_date <= $12) \
             AND ($13::uuid[] IS NULL OR e.id = ANY ($13)) \
             AND ($19::text IS NULL OR ($19 = 'PRESENT') = (e.iban_enc IS NOT NULL)) \
             AND ($20::text IS NULL OR c.contract_type = $20) \
             AND ($21::date IS NULL OR e.hire_date >= $21) AND ($22::date IS NULL OR e.hire_date <= $22) \
             AND ($23::text IS NULL OR ($23 = 'LINKED') = (e.membership_id IS NOT NULL)) \
             AND ($25::uuid IS NULL OR e.business_unit_id = $25) \
             AND ($26::uuid IS NULL OR e.grade_id = $26) \
             AND ($27::uuid IS NULL OR e.work_location_id IN ( \
                  SELECT id FROM work_locations WHERE tenant_id = $1 AND area_id = $27))), \
         s AS ( \
           SELECT f.*, \
             array_remove(ARRAY[ \
               CASE WHEN f.working THEN 'ACTIVE' END, \
               CASE WHEN f.working AND f.hire_date <= $14::date AND f.hire_date > $14::date - $24::integer \
                    THEN 'NEW' END, \
               CASE WHEN f.working AND f.hire_date <= $14::date AND f.probation_end_date >= $14::date \
                    THEN 'PROBATION' END, \
               CASE WHEN f.end_date >= $14::date THEN 'NOTICE' END, \
               CASE WHEN NOT f.working THEN 'TERMINATED' END]::text[], NULL::text) AS states, \
             EXISTS ( \
               SELECT 1 FROM (VALUES ('CONTRACT', f.contract_end_date), ('ID', f.id_expiry_date), \
                                     ('PASSPORT', f.passport_expiry_date)) AS d (kind, day) \
               WHERE d.day IS NOT NULL AND ($17::text IS NULL OR d.kind = $17) \
                 AND CASE $16::text \
                       WHEN 'EXPIRED' THEN d.day < $14::date \
                       WHEN 'EXPIRING' THEN d.day >= $14::date AND d.day <= $14::date + $18::integer \
                       ELSE d.day <= $14::date + $18::integer END) AS documents_due \
           FROM f), \
         m AS ( \
           SELECT s.* FROM s \
           WHERE ($15::text IS NULL OR $15 = ANY (s.states)) \
             AND ($16::text IS NULL OR s.documents_due)) "
    };
}

/// The text key of a sort by a text column ($31 = the column code); NULL for any other order. Every
/// column of [`EmployeeColumn::sort_kind`] `Text` has its line (unit test). Grades sort by the
/// company's ladder (`sort_order`, as three digits).
macro_rules! text_sort_key {
    () => {
        "CASE $31::text \
           WHEN 'EMPLOYEE_CODE' THEN e.employee_code \
           WHEN 'NAME_AR' THEN concat_ws(' ', e.first_name_ar, e.second_name_ar, e.third_name_ar, e.family_name_ar) \
           WHEN 'NAME_EN' THEN concat_ws(' ', e.first_name_en, e.second_name_en, e.third_name_en, e.family_name_en) \
           WHEN 'STATUS' THEN e.status \
           WHEN 'ORG_UNIT' THEN u.name_ar \
           WHEN 'POSITION' THEN p.title_ar \
           WHEN 'MANAGER' THEN nullif(concat_ws(' ', mg.first_name_ar, mg.second_name_ar, mg.third_name_ar, \
                                                  mg.family_name_ar), '') \
           WHEN 'WORK_LOCATION' THEN w.name_ar \
           WHEN 'BUSINESS_UNIT' THEN bu.name_ar \
           WHEN 'GRADE' THEN lpad(gr.sort_order::text, 3, '0') \
           WHEN 'AREA' THEN ar.name_ar \
           WHEN 'NATIONALITY' THEN e.nationality \
           WHEN 'GENDER' THEN e.gender \
           WHEN 'CONTRACT_TYPE' THEN m.contract_type \
           WHEN 'WORK_EMAIL' THEN e.work_email END"
    };
}

/// The date key of a sort by a date column ($31), as [`text_sort_key!`].
macro_rules! date_sort_key {
    () => {
        "CASE $31::text \
           WHEN 'HIRE_DATE' THEN e.hire_date \
           WHEN 'END_DATE' THEN e.end_date \
           WHEN 'CONTRACT_END' THEN m.contract_end_date \
           WHEN 'PROBATION_END' THEN m.probation_end_date \
           WHEN 'ID_EXPIRY' THEN m.id_expiry_date \
           WHEN 'PASSPORT_EXPIRY' THEN m.passport_expiry_date END"
    };
}

/// Where a page of the list starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListStart {
    First,
    /// After this (employee code, id): the default order (keyset).
    After(String, Uuid),
    /// After this many rows: any other order.
    Skip(i64),
}

impl ListStart {
    /// The start a page `cursor` names for `sort`. A cursor of another order = 400 `cursor`
    /// INVALID_VALUE (the order changed between two pages: start again).
    fn of(cursor: Option<&str>, sort: Option<EmployeeSort>) -> Result<ListStart, AppError> {
        let Some(cursor) = cursor else {
            return Ok(ListStart::First);
        };
        let invalid = || AppError::validation(vec![field_error("cursor", "INVALID_VALUE")]);
        let (key, id) = decode_cursor(cursor)?;
        let sorted = sort.filter(|sort| !sort.is_default());
        match (key.strip_prefix(SORTED_CURSOR), sorted) {
            (Some(rest), Some(sort)) if id.is_nil() => {
                let (order, skip) = rest.rsplit_once('.').ok_or_else(invalid)?;
                if order != sort_text(sort) {
                    return Err(invalid());
                }
                let skip: i64 = skip.parse().map_err(|_| invalid())?;
                if skip < 0 {
                    return Err(invalid());
                }
                Ok(ListStart::Skip(skip))
            }
            (_, None) if !id.is_nil() => Ok(ListStart::After(key, id)),
            _ => Err(invalid()),
        }
    }
}

/// The first character of the key of a cursor of a sorted list (an employee code never has it).
const SORTED_CURSOR: char = '~';

fn sort_text(sort: EmployeeSort) -> String {
    format!(
        "{}.{}",
        sort.column.code(),
        if sort.descending { "DESC" } else { "ASC" }
    )
}

/// Binds the values of [`filtered!`] ($1–$27) in order.
macro_rules! bind_filter {
    ($query:expr, $binds:expr) => {{
        let binds = &$binds;
        $query
            .bind(binds.tenant)
            .bind(binds.q.as_deref())
            .bind(&binds.indexes)
            .bind(binds.legal_entity_id)
            .bind(binds.org_unit_id)
            .bind(binds.status)
            .bind(binds.nationality.as_deref())
            .bind(binds.position_id)
            .bind(binds.manager_id)
            .bind(binds.work_location_id)
            .bind(binds.contract_end_from)
            .bind(binds.contract_end_to)
            .bind(binds.allowed.as_deref())
            .bind(binds.today)
            .bind(binds.employment_state)
            .bind(binds.document_expiry)
            .bind(binds.expiry_document)
            .bind(binds.within_days)
            .bind(binds.payment_details)
            .bind(binds.contract_type)
            .bind(binds.hire_date_from)
            .bind(binds.hire_date_to)
            .bind(binds.user_account)
            .bind(binds.new_days)
            .bind(binds.business_unit_id)
            .bind(binds.grade_id)
            .bind(binds.area_id)
    }};
}

/// The values of [`filtered!`].
struct Binds {
    tenant: Uuid,
    q: Option<String>,
    indexes: Vec<Vec<u8>>,
    legal_entity_id: Option<Uuid>,
    org_unit_id: Option<Uuid>,
    status: Option<&'static str>,
    nationality: Option<String>,
    position_id: Option<Uuid>,
    manager_id: Option<Uuid>,
    work_location_id: Option<Uuid>,
    contract_end_from: Option<NaiveDate>,
    contract_end_to: Option<NaiveDate>,
    allowed: Option<Vec<Uuid>>,
    today: NaiveDate,
    employment_state: Option<&'static str>,
    document_expiry: Option<&'static str>,
    expiry_document: Option<&'static str>,
    within_days: i32,
    payment_details: Option<&'static str>,
    contract_type: Option<&'static str>,
    hire_date_from: Option<NaiveDate>,
    hire_date_to: Option<NaiveDate>,
    user_account: Option<&'static str>,
    new_days: i32,
    business_unit_id: Option<Uuid>,
    grade_id: Option<Uuid>,
    area_id: Option<Uuid>,
}

/// Needs `people.employee.read` at any scope: a reader of some employees sees only those
/// (`limited`). Columns beyond the list need their right (403 otherwise). Without request data for
/// the audit (tests and internal callers); the API uses [`list_audited`].
pub async fn list(
    ctx: &Ctx<'_>,
    filter: &EmployeeFilter,
    page: &PageRequest,
) -> Result<EmployeePage, AppError> {
    list_audited(ctx, &RequestMeta::default(), filter, page).await
}

/// [`list`]; a page that shows personal or identity columns is audited (which columns and how many
/// people, never a value).
pub async fn list_audited(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    filter: &EmployeeFilter,
    page: &PageRequest,
) -> Result<EmployeePage, AppError> {
    let start = ListStart::of(page.cursor.as_deref(), filter.sort)?;
    filter.checked()?;
    let mut tx = ctx
        .database
        .begin_tenant(&ctx.caller.principal.tenant)
        .await?;
    let reader = ListReader::of(ctx.caller, &mut tx).await?;
    let items = matching(
        &mut tx,
        ctx.keyring,
        filter,
        &reader,
        &start,
        i64::from(page.limit) + 1,
    )
    .await?;
    let shown = items
        .len()
        .min(usize::try_from(page.limit).unwrap_or(usize::MAX));
    record_columns_read(&mut tx, ctx, meta, &filter.columns, shown).await?;
    tx.commit().await?;
    let sorted = filter.sort.filter(|sort| !sort.is_default());
    let skipped = match start {
        ListStart::Skip(skip) => skip,
        _ => 0,
    };
    let (items, page) = page_of(items, page.limit, |last| match sorted {
        None => encode_cursor(&last.employee_code, last.id),
        Some(sort) => encode_cursor(
            &format!(
                "{SORTED_CURSOR}{}.{}",
                sort_text(sort),
                skipped + i64::from(page.limit)
            ),
            Uuid::nil(),
        ),
    })?;
    Ok(EmployeePage {
        items,
        page,
        limited: reader.limited(),
    })
}

/// How many employees each quick filter finds among those `filter` finds (its own state filter
/// included), within the reader's reach only. Needs `people.employee.read` at any scope.
pub async fn counts(ctx: &Ctx<'_>, filter: &EmployeeFilter) -> Result<EmployeeCounts, AppError> {
    filter.checked()?;
    let mut tx = ctx
        .database
        .begin_tenant(&ctx.caller.principal.tenant)
        .await?;
    let reader = ListReader::of(ctx.caller, &mut tx).await?;
    let Some((binds, _)) = binds(&mut tx, ctx.keyring, filter, &reader).await? else {
        tx.commit().await?;
        return Ok(EmployeeCounts {
            all: 0,
            active: 0,
            new: 0,
            probation: 0,
            notice: 0,
            terminated: 0,
            documents: 0,
            without_user_account: 0,
            limited: reader.limited(),
        });
    };
    let row = bind_filter!(
        sqlx::query(concat!(
            filtered!(),
            "SELECT count(*) AS all_count, \
               count(*) FILTER (WHERE m.working) AS active_count, \
               count(*) FILTER (WHERE 'NEW' = ANY (m.states)) AS new_count, \
               count(*) FILTER (WHERE 'PROBATION' = ANY (m.states)) AS probation_count, \
               count(*) FILTER (WHERE 'NOTICE' = ANY (m.states)) AS notice_count, \
               count(*) FILTER (WHERE NOT m.working) AS terminated_count, \
               count(*) FILTER (WHERE m.working AND m.documents_due) AS documents_count, \
               count(*) FILTER (WHERE m.working AND m.membership_id IS NULL) AS without_account_count \
             FROM m"
        )),
        binds
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("count employees"))?;
    tx.commit().await?;
    let count = |column: &str| -> Result<i64, AppError> {
        row.try_get(column)
            .map_err(query_failed("read employee counts"))
    };
    Ok(EmployeeCounts {
        all: count("all_count")?,
        active: count("active_count")?,
        new: count("new_count")?,
        probation: count("probation_count")?,
        notice: count("notice_count")?,
        terminated: count("terminated_count")?,
        documents: count("documents_count")?,
        without_user_account: count("without_account_count")?,
        limited: reader.limited(),
    })
}

/// The employees `filter` finds among those `reader` may read, by employee code, after the
/// (code, id) of `after`, at most `limit`. The one query of the list and of its download, so that
/// both hold the same people (the counts share its filter part). `reader` decides which of the
/// company's own fields (T-0238) and which columns beyond the list may be asked for (403 otherwise).
pub async fn matching(
    tx: &mut TenantTx,
    keyring: Option<&Keyring>,
    filter: &EmployeeFilter,
    reader: &ListReader,
    start: &ListStart,
    limit: i64,
) -> Result<Vec<EmployeeSummary>, AppError> {
    reader.check_columns(&filter.columns)?;
    // The default order runs on the keyset; any other one by position.
    let sort = filter.sort.filter(|sort| !sort.is_default());
    let (after, skip) = match start {
        ListStart::First => (None, 0_i64),
        ListStart::After(code, id) if sort.is_none() => (Some((code.clone(), *id)), 0),
        ListStart::Skip(skip) if sort.is_some() => (None, *skip),
        _ => {
            return Err(AppError::validation(vec![field_error(
                "cursor",
                "INVALID_VALUE",
            )]));
        }
    };
    let Some((binds, custom)) = binds(tx, keyring, filter, reader).await? else {
        return Ok(Vec::new());
    };
    let rows = bind_filter!(
        sqlx::query(concat!(
            filtered!(),
            "SELECT e.id, e.employee_code, e.first_name_ar, e.second_name_ar, e.third_name_ar, e.family_name_ar, \
               e.first_name_en, e.second_name_en, e.third_name_en, e.family_name_en, e.status, e.nationality, \
               e.gender, e.hire_date, e.end_date, e.legal_entity_id, e.org_unit_id, e.position_id, e.manager_id, \
               u.name_ar AS org_unit_name_ar, u.name_en AS org_unit_name_en, \
               p.title_ar AS position_title_ar, p.title_en AS position_title_en, \
               concat_ws(' ', mg.first_name_ar, mg.second_name_ar, mg.third_name_ar, mg.family_name_ar) AS manager_name_ar, \
               concat_ws(' ', mg.first_name_en, mg.second_name_en, mg.third_name_en, mg.family_name_en) AS manager_name_en, \
               e.work_location_id, w.name_ar AS work_location_name_ar, w.name_en AS work_location_name_en, \
               e.work_email, m.contract_type, m.contract_end_date, m.probation_end_date, m.id_expiry_date, \
               m.passport_expiry_date, m.has_iban, (m.membership_id IS NOT NULL) AS has_user_account, m.states, \
               e.mobile, e.birth_date, e.birth_date_hijri, e.national_id_enc, e.iqama_number_enc, e.passport_number_enc, \
               pd.id AS private_id, pd.personal_email_enc, t.reason AS leaving_reason, \
               e.business_unit_id, bu.name_ar AS business_unit_name_ar, bu.name_en AS business_unit_name_en, \
               e.grade_id, gr.name_ar AS grade_name_ar, gr.name_en AS grade_name_en, \
               ar.id AS area_id, ar.name_ar AS area_name_ar, ar.name_en AS area_name_en \
             FROM m \
             JOIN employees e ON e.tenant_id = $1 AND e.id = m.id \
             LEFT JOIN org_units u ON u.tenant_id = e.tenant_id AND u.id = e.org_unit_id \
             LEFT JOIN positions p ON p.tenant_id = e.tenant_id AND p.id = e.position_id \
             LEFT JOIN employees mg ON mg.tenant_id = e.tenant_id AND mg.id = e.manager_id \
             LEFT JOIN work_locations w ON w.tenant_id = e.tenant_id AND w.id = e.work_location_id \
             LEFT JOIN business_units bu ON bu.tenant_id = e.tenant_id AND bu.id = e.business_unit_id \
             LEFT JOIN grades gr ON gr.tenant_id = e.tenant_id AND gr.id = e.grade_id \
             LEFT JOIN areas ar ON ar.tenant_id = w.tenant_id AND ar.id = w.area_id \
             LEFT JOIN employee_private_details pd ON pd.tenant_id = e.tenant_id AND pd.employee_id = e.id \
             LEFT JOIN LATERAL ( \
               SELECT coalesce(ev.reason, (SELECT ch ->> 'after' FROM jsonb_array_elements(ev.changes) AS ch \
                                           WHERE ch ->> 'field' = 'reason' LIMIT 1)) AS reason \
               FROM employment_events ev \
               WHERE ev.tenant_id = e.tenant_id AND ev.employee_id = e.id AND ev.event_type = 'TERMINATION' \
               ORDER BY ev.effective_date DESC, ev.created_at DESC, ev.id DESC LIMIT 1) t ON true \
             WHERE ($28::text IS NULL OR (e.employee_code, e.id) > ($28::text, $29::uuid)) \
             ORDER BY \
               CASE WHEN NOT $32 THEN ",
            text_sort_key!(),
            " END ASC NULLS LAST, \
               CASE WHEN $32 THEN ",
            text_sort_key!(),
            " END DESC NULLS LAST, \
               CASE WHEN NOT $32 THEN ",
            date_sort_key!(),
            " END ASC NULLS LAST, \
               CASE WHEN $32 THEN ",
            date_sort_key!(),
            " END DESC NULLS LAST, \
               e.employee_code, e.id \
             OFFSET $33 LIMIT $30"
        )),
        binds
    )
    .bind(after.as_ref().map(|(code, _)| code.clone()))
    .bind(after.as_ref().map(|(_, id)| *id))
    .bind(limit)
    .bind(sort.map(|sort| sort.column.code()))
    .bind(sort.is_some_and(|sort| sort.descending))
    .bind(skip)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list employees"))?;
    let asked = |column: EmployeeColumn| filter.columns.contains(&column);
    let mut items = Vec::with_capacity(rows.len());
    for row in &rows {
        let mut item = to_summary(row).map_err(query_failed("read employee"))?;
        let sealed = |column: &str| -> Result<Option<Vec<u8>>, AppError> {
            row.try_get(column).map_err(query_failed("read employee"))
        };
        if asked(EmployeeColumn::IdNumber) {
            let national = sealed("national_id_enc")?;
            let iqama = sealed("iqama_number_enc")?;
            // Masked to the last 4 in the list and its file (T-0116 q818-1); the whole number only through the
            // audited reveal. The search runs on the blind index of the whole number.
            item.id_number = match NATIONAL_ID
                .open_opt(keyring, tx, item.id, national.as_deref())
                .await?
            {
                Some(number) => Some(number),
                None => {
                    IQAMA
                        .open_opt(keyring, tx, item.id, iqama.as_deref())
                        .await?
                }
            }
            .as_deref()
            .map(mask);
        }
        if asked(EmployeeColumn::PassportNumber) {
            let passport = sealed("passport_number_enc")?;
            item.passport_number = PASSPORT
                .open_opt(keyring, tx, item.id, passport.as_deref())
                .await?
                .as_deref()
                .map(mask);
        }
        if asked(EmployeeColumn::PersonalEmail) {
            let private: Option<Uuid> = row
                .try_get("private_id")
                .map_err(query_failed("read employee"))?;
            let email = sealed("personal_email_enc")?;
            if let Some(private) = private {
                item.personal_email = PERSONAL_EMAIL
                    .open_opt(keyring, tx, private, email.as_deref())
                    .await?;
            }
        }
        let text = |column: &str| -> Result<Option<String>, AppError> {
            row.try_get(column).map_err(query_failed("read employee"))
        };
        if asked(EmployeeColumn::LeavingReason) {
            item.leaving_reason = text("leaving_reason")?;
        }
        if asked(EmployeeColumn::Mobile) {
            item.mobile = text("mobile")?;
        }
        if asked(EmployeeColumn::BirthDate) {
            item.birth_date = recorded(
                row.try_get("birth_date")
                    .map_err(query_failed("read employee"))?,
                row.try_get("birth_date_hijri")
                    .map_err(query_failed("read employee"))?,
            )
            .map_err(query_failed("read employee"))?;
        }
        items.push(item);
    }
    if !custom.columns.is_empty() {
        let ids: Vec<Uuid> = items.iter().map(|item| item.id).collect();
        let mut values = custom.values(tx, &ids).await?;
        for item in &mut items {
            item.custom_values = values.remove(&item.id).unwrap_or_default();
        }
    }
    Ok(items)
}

/// The values of the list's filter part (`filtered!`, parameters $1–$27), or `None` when nobody
/// can match (an empty reach, group or custom-field condition).
async fn binds(
    tx: &mut TenantTx,
    keyring: Option<&Keyring>,
    filter: &EmployeeFilter,
    reader: &ListReader,
) -> Result<Option<(Binds, CheckedList)>, AppError> {
    let q = filter.checked()?;
    let mut indexes: Vec<Vec<u8>> = Vec::new();
    if let (Some(q), Some(keyring)) = (q, keyring)
        && (is_national_id(q) || is_iqama(q))
    {
        indexes.extend(NATIONAL_ID.candidates(keyring, tx, q).await?);
        indexes.extend(IQAMA.candidates(keyring, tx, q).await?);
    }
    let custom = filter.custom.check(tx, reader.rights).await?;
    let today = today(tx).await?;
    let group = match filter.group_id {
        None => None,
        Some(group) => {
            // A group on a PERSONAL field is a filter on that field: the same right as the direct
            // custom-field filter (T-0240).
            groups::require_personal_right(tx, reader.rights, &[group]).await?;
            let mut members = groups::resolve::resolve(tx, &[group], None, today).await?;
            let members = members
                .remove(&group)
                .ok_or_else(|| AppError::validation(vec![field_error("group_id", "NOT_FOUND")]))?;
            Some(members.into_iter().map(|(employee, _)| employee).collect())
        }
    };
    let allowed = both(both(reader.scope.ids(), custom.allowed.clone()), group);
    if allowed.as_ref().is_some_and(Vec::is_empty) {
        return Ok(None);
    }
    let binds = Binds {
        tenant: *tx.tenant().tenant_id.as_uuid(),
        q: q.map(like_pattern),
        indexes,
        legal_entity_id: filter.legal_entity_id,
        org_unit_id: filter.org_unit_id,
        status: filter.status.map(EmployeeStatus::db_value),
        nationality: filter.nationality.clone(),
        position_id: filter.position_id,
        manager_id: filter.manager_id,
        work_location_id: filter.work_location_id,
        contract_end_from: filter.contract_end_from.map(|day| day.as_naive()),
        contract_end_to: filter.contract_end_to.map(|day| day.as_naive()),
        allowed,
        today,
        employment_state: filter.employment_state.map(EmploymentState::db_value),
        document_expiry: filter.document_expiry.map(DocumentExpiry::db_value),
        expiry_document: filter.expiry_document.map(ExpiryDocument::db_value),
        within_days: filter.within_days(),
        payment_details: filter.payment_details.map(PaymentDetails::db_value),
        contract_type: filter.contract_type.map(ContractType::db_value),
        hire_date_from: filter.hire_date_from.map(|day| day.as_naive()),
        hire_date_to: filter.hire_date_to.map(|day| day.as_naive()),
        user_account: filter.user_account.map(UserAccount::db_value),
        new_days: NEW_DAYS,
        business_unit_id: filter.business_unit_id,
        grade_id: filter.grade_id,
        area_id: filter.area_id,
    };
    Ok(Some((binds, custom)))
}

/// A page or a file that shows personal or identity columns: one audit row with the column codes
/// and the number of people, never a value (T-0200 rule: every opening of personal data is
/// recorded).
pub(crate) async fn record_columns_read(
    tx: &mut TenantTx,
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    columns: &[EmployeeColumn],
    rows: usize,
) -> Result<(), AppError> {
    let codes: Vec<&str> = columns
        .iter()
        .filter(|column| column.on_request())
        .map(|column| column.code())
        .collect();
    if codes.is_empty() || rows == 0 {
        return Ok(());
    }
    audit::record(
        tx,
        &Actor::from_principal(&ctx.caller.principal),
        meta,
        AuditEvent {
            action: LIST_COLUMNS_READ,
            entity_type: "employee_list",
            entity_id: None,
            before: None,
            after: Some(serde_json::json!({ "columns": codes, "row_count": rows })),
        },
    )
    .await?;
    Ok(())
}

/// Needs `people.employee.read`. 404 when not one of the company's employees.
pub async fn get(ctx: &Ctx<'_>, id: Uuid) -> Result<Employee, AppError> {
    let mut tx = ctx
        .database
        .begin_tenant(&ctx.caller.principal.tenant)
        .await?;
    ctx.caller.require(&mut tx, EMPLOYEE_READ).await?;
    let employee = find(&mut tx, ctx.keyring, id, false)
        .await?
        .ok_or_else(AppError::not_found)?;
    tx.commit().await?;
    Ok(employee)
}

/// Needs `people.employee.write`. Starts ACTIVE, writes a HIRE event. Audited.
pub async fn create(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    input: &EmployeeInput,
) -> Result<Employee, AppError> {
    let mut tx = ctx
        .database
        .begin_tenant(&ctx.caller.principal.tenant)
        .await?;
    ctx.caller.require(&mut tx, EMPLOYEE_WRITE).await?;
    let employee = create_in(&mut tx, ctx, meta, input).await?;
    tx.commit().await?;
    Ok(employee)
}

/// [`create`] in the caller's transaction, after his check of `people.employee.write` (also used to
/// finish a draft, T-0210).
pub(crate) async fn create_in(
    tx: &mut TenantTx,
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    input: &EmployeeInput,
) -> Result<Employee, AppError> {
    refuse_moves(input, &at_creation(input))?;
    let input = validate(input)?;
    refuse_inactive_values(tx, &input).await?;
    let employee = insert(tx, ctx.keyring, &input).await?;
    events::append(
        tx,
        employee.id,
        EmploymentEventType::Hire,
        input.hire_date,
        &[],
    )
    .await?;
    record(
        tx,
        ctx,
        meta,
        EMPLOYEE_CREATE,
        employee.id,
        None,
        Some(snapshot(&employee, &[])),
    )
    .await?;
    Ok(employee)
}

/// 400 INACTIVE on `business_unit_id` / `grade_id` for a value that is switched off: it stays on the
/// files that have it, a new file does not get it (T-0249). An unknown id is left to its foreign key.
async fn refuse_inactive_values(tx: &mut TenantTx, input: &Validated) -> Result<(), AppError> {
    let switched_off: (bool, bool) = sqlx::query_as(
        "SELECT EXISTS (SELECT 1 FROM business_units WHERE tenant_id = $1 AND id = $2 AND NOT active), \
                EXISTS (SELECT 1 FROM grades WHERE tenant_id = $1 AND id = $3 AND NOT active)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(input.business_unit_id)
    .bind(input.grade_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("check catalogue values"))?;
    let mut check = Check::default();
    if switched_off.0 {
        check.fail("business_unit_id", "INACTIVE");
    }
    if switched_off.1 {
        check.fail("grade_id", "INACTIVE");
    }
    check.finish()
}

/// The insert of a validated employee (also used by the demo seed): row first, then the sealed
/// columns (their binding needs the row id).
pub(crate) async fn insert(
    tx: &mut TenantTx,
    keyring: Option<&Keyring>,
    input: &Validated,
) -> Result<Employee, AppError> {
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO employees (tenant_id, employee_code, first_name_ar, second_name_ar, third_name_ar, \
           family_name_ar, first_name_en, second_name_en, third_name_en, family_name_en, nationality, gender, \
           birth_date, birth_date_hijri, mobile, status, hire_date, legal_entity_id, org_unit_id, position_id, \
           manager_id, business_unit_id, grade_id) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, 'ACTIVE', $16, $17, $18, $19, $20, \
           $21, $22) \
         RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&input.employee_code)
    .bind(&input.first_name_ar)
    .bind(&input.second_name_ar)
    .bind(&input.third_name_ar)
    .bind(&input.family_name_ar)
    .bind(&input.first_name_en)
    .bind(&input.second_name_en)
    .bind(&input.third_name_en)
    .bind(&input.family_name_en)
    .bind(&input.nationality)
    .bind(input.gender.db_value())
    .bind(input.birth_date)
    .bind(&input.birth_date_hijri)
    .bind(&input.mobile)
    .bind(input.hire_date)
    .bind(input.legal_entity_id)
    .bind(input.org_unit_id)
    .bind(input.position_id)
    .bind(input.manager_id)
    .bind(input.business_unit_id)
    .bind(input.grade_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(write_failed("create employee", FIELDS))?;
    write_sealed(tx, keyring, id, input).await?;
    find(tx, keyring, id, false)
        .await?
        .ok_or_else(AppError::internal)
}

/// Replaces every writable field but the placement. Needs `people.employee.write`. Unit,
/// position, manager, work location, business unit and grade are never written here: they move with
/// [`crate::employment_changes`] only, and another value is 409 `USE_EMPLOYMENT_CHANGE` (T-0220).
/// Writes a TRANSFER event (effective today) for another legal entity. Audited. `follows` hears of
/// a changed hire date in the same transaction.
pub async fn update(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &EmployeeInput,
    follows: &dyn ServiceDates,
) -> Result<Employee, AppError> {
    let mut tx = ctx
        .database
        .begin_tenant(&ctx.caller.principal.tenant)
        .await?;
    ctx.caller.require(&mut tx, EMPLOYEE_WRITE).await?;
    follows.before_change(&mut tx).await?;
    let after = update_in(&mut tx, ctx, meta, id, input, follows).await?;
    tx.commit().await?;
    Ok(after)
}

/// [`update`] in the caller's transaction, after his check of `people.employee.write` and after
/// `follows.before_change` (once per transaction, before any employee row is locked). T-0151: many files from one
/// Excel file.
pub(crate) async fn update_in(
    tx: &mut TenantTx,
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &EmployeeInput,
    follows: &dyn ServiceDates,
) -> Result<Employee, AppError> {
    // Reads show the identity numbers and the IBAN masked (s818-1, q818-1): a mask sent back unchanged keeps the
    // stored number, before any check of its format.
    let stored = stored_numbers(tx, ctx.keyring, id)
        .await?
        .unwrap_or_default();
    let wanted = &EmployeeInput {
        national_id: unmask(&input.national_id, stored.national_id.as_deref()),
        iqama_number: unmask(&input.iqama_number, stored.iqama_number.as_deref()),
        passport_number: unmask(&input.passport_number, stored.passport_number.as_deref()),
        iban: unmask(&input.iban, stored.iban.as_deref()),
        ..input.clone()
    };
    let input = validate(wanted)?;
    let before_indexes = sealed_indexes(tx, id).await?;
    let before = find(tx, ctx.keyring, id, true)
        .await?
        .ok_or_else(AppError::not_found)?;
    // Read under the row lock: a job change made since the caller read the employee is seen.
    refuse_moves(wanted, &placement_of(tx, id).await?)?;
    if let Some(end_date) = before.end_date
        && end_date.as_naive() < input.hire_date
    {
        let mut check = Check::default();
        check.fail("hire_date", "AFTER_END_DATE");
        check.finish()?;
    }
    sqlx::query(
        "UPDATE employees SET employee_code = $3, first_name_ar = $4, second_name_ar = $5, third_name_ar = $6, \
           family_name_ar = $7, first_name_en = $8, second_name_en = $9, third_name_en = $10, \
           family_name_en = $11, nationality = $12, gender = $13, birth_date = $14, birth_date_hijri = $15, \
           mobile = $16, hire_date = $17, legal_entity_id = $18 \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(&input.employee_code)
    .bind(&input.first_name_ar)
    .bind(&input.second_name_ar)
    .bind(&input.third_name_ar)
    .bind(&input.family_name_ar)
    .bind(&input.first_name_en)
    .bind(&input.second_name_en)
    .bind(&input.third_name_en)
    .bind(&input.family_name_en)
    .bind(&input.nationality)
    .bind(input.gender.db_value())
    .bind(input.birth_date)
    .bind(&input.birth_date_hijri)
    .bind(&input.mobile)
    .bind(input.hire_date)
    .bind(input.legal_entity_id)
    .execute(&mut **tx)
    .await
    .map_err(write_failed("update employee", FIELDS))?;
    write_sealed(tx, ctx.keyring, id, &input).await?;
    if before.nationality != input.nationality {
        crate::payroll_details::forget_case(tx, ctx, meta, id).await?;
    }
    let after = find(tx, ctx.keyring, id, false)
        .await?
        .ok_or_else(AppError::internal)?;
    // The age matters for the pension of a Saudi only.
    if before.nationality != after.nationality
        || (after.nationality == "SAU" && before.birth_date != after.birth_date)
    {
        follows.insurance_changed(tx, id).await?;
    }
    let after_indexes = sealed_indexes(tx, id).await?;
    let identity_changed: Vec<&str> = ["national_id", "iqama_number", "passport_number", "iban"]
        .into_iter()
        .zip(before_indexes.iter().zip(after_indexes.iter()))
        .filter(|(_, (before, after))| before != after)
        .map(|(field, _)| field)
        .collect();
    if identity_changed.contains(&"iban") {
        crate::directory::notify_bank_change(tx, id, ctx.caller.principal.membership_id).await?;
    }

    if let Some(entity) = change(
        "legal_entity_id",
        Some(before.legal_entity_id.to_string()),
        Some(after.legal_entity_id.to_string()),
    ) {
        let effective = today(tx).await?;
        events::append(tx, id, EmploymentEventType::Transfer, effective, &[entity]).await?;
    }

    let before_value = snapshot(&before, &[]);
    let after_value = snapshot(&after, &identity_changed);
    if before_value != after_value {
        record(
            tx,
            ctx,
            meta,
            EMPLOYEE_UPDATE,
            id,
            Some(before_value),
            Some(after_value),
        )
        .await?;
    }
    let (was, now) = (before.hire_date.as_naive(), after.hire_date.as_naive());
    if let Some(days) = service_dates::hire_days(id, was, now) {
        follows.changed(tx, days).await?;
    }
    Ok(after)
}

/// Sets INACTIVE + `end_date`, writes a TERMINATION event. Needs `people.employee.write`. 409
/// CONFLICT (`status` ALREADY_INACTIVE) when already inactive. Audited. `follows` hears of the days
/// after the end in the same transaction.
pub async fn deactivate(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &DeactivateInput,
    follows: &dyn ServiceDates,
) -> Result<Employee, AppError> {
    let mut check = Check::default();
    let reason = check.opt_text("reason", &input.reason, 200);
    check.finish()?;
    let mut tx = ctx
        .database
        .begin_tenant(&ctx.caller.principal.tenant)
        .await?;
    ctx.caller.require(&mut tx, EMPLOYEE_WRITE).await?;
    follows.before_change(&mut tx).await?;
    let before = find(&mut tx, ctx.keyring, id, true)
        .await?
        .ok_or_else(AppError::not_found)?;
    if before.status == EmployeeStatus::Inactive {
        return Err(AppError {
            code: kernel::ErrorCode::Conflict,
            message: "The employee is already inactive.".to_owned(),
            details: vec![field_error("status", "ALREADY_INACTIVE")],
        });
    }
    if input.end_date < before.hire_date {
        let mut check = Check::default();
        check.fail("end_date", "BEFORE_HIRE_DATE");
        check.finish()?;
    }
    sqlx::query(
        "UPDATE employees SET status = 'INACTIVE', end_date = $3 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(input.end_date.as_naive())
    .execute(&mut *tx)
    .await
    .map_err(write_failed("deactivate employee", &[]))?;
    let changes: Vec<FieldChange> = change("reason", None, reason).into_iter().collect();
    events::append(
        &mut tx,
        id,
        EmploymentEventType::Termination,
        input.end_date.as_naive(),
        &changes,
    )
    .await?;
    let after = find(&mut tx, ctx.keyring, id, false)
        .await?
        .ok_or_else(AppError::internal)?;
    record(
        &mut tx,
        ctx,
        meta,
        EMPLOYEE_DEACTIVATE,
        id,
        Some(snapshot(&before, &[])),
        Some(snapshot(&after, &[])),
    )
    .await?;
    if let Some(from) = input.end_date.as_naive().succ_opt() {
        let days = ServiceDaysChanged {
            employee_id: id,
            from,
            to: None,
        };
        follows.changed(&mut tx, days).await?;
    }
    tx.commit().await?;
    Ok(after)
}

/// 404 unless `id` is one of the tenant's employees (for sub-resources).
pub(crate) async fn ensure_exists(tx: &mut TenantTx, id: Uuid) -> Result<(), AppError> {
    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM employees WHERE tenant_id = $1 AND id = $2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("find employee"))?;
    if exists {
        Ok(())
    } else {
        Err(AppError::not_found())
    }
}

/// Locks the employee row (so that limits and one-per-employee rows hold under concurrency); 404
/// unless `id` is one of the tenant's employees.
pub(crate) async fn lock(tx: &mut TenantTx, id: Uuid) -> Result<(), AppError> {
    let found: Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM employees WHERE tenant_id = $1 AND id = $2 FOR UPDATE")
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(query_failed("lock employee"))?;
    found.map(|_| ()).ok_or_else(AppError::not_found)
}

/// The validated, normalized input.
pub(crate) struct Validated {
    pub employee_code: String,
    pub first_name_ar: String,
    pub second_name_ar: Option<String>,
    pub third_name_ar: Option<String>,
    pub family_name_ar: String,
    pub first_name_en: String,
    pub second_name_en: Option<String>,
    pub third_name_en: Option<String>,
    pub family_name_en: String,
    pub national_id: Option<String>,
    pub iqama_number: Option<String>,
    pub passport_number: Option<String>,
    pub iban: Option<String>,
    pub nationality: String,
    pub gender: Gender,
    pub birth_date: Option<NaiveDate>,
    pub birth_date_hijri: Option<String>,
    pub mobile: Option<String>,
    pub hire_date: NaiveDate,
    pub legal_entity_id: Uuid,
    pub org_unit_id: Option<Uuid>,
    pub position_id: Option<Uuid>,
    pub manager_id: Option<Uuid>,
    pub business_unit_id: Option<Uuid>,
    pub grade_id: Option<Uuid>,
}

/// Where a new employee starts: what the input says, without a work location.
fn at_creation(input: &EmployeeInput) -> EmploymentPlacement {
    EmploymentPlacement {
        org_unit_id: input.org_unit_id.flatten(),
        position_id: input.position_id.flatten(),
        manager_id: input.manager_id.flatten(),
        work_location_id: None,
        business_unit_id: input.business_unit_id.flatten(),
        grade_id: input.grade_id.flatten(),
    }
}

/// 409 `USE_EMPLOYMENT_CHANGE` for every placement field sent with another value than `now`.
fn refuse_moves(input: &EmployeeInput, now: &EmploymentPlacement) -> Result<(), AppError> {
    let details: Vec<_> = [
        ("org_unit_id", input.org_unit_id, now.org_unit_id),
        ("position_id", input.position_id, now.position_id),
        ("manager_id", input.manager_id, now.manager_id),
        (
            "work_location_id",
            input.work_location_id,
            now.work_location_id,
        ),
        (
            "business_unit_id",
            input.business_unit_id,
            now.business_unit_id,
        ),
        ("grade_id", input.grade_id, now.grade_id),
    ]
    .into_iter()
    .filter(|(_, sent, now)| sent.is_some_and(|value| value != *now))
    .map(|(field, ..)| field_error(field, "USE_EMPLOYMENT_CHANGE"))
    .collect();
    if details.is_empty() {
        return Ok(());
    }
    Err(AppError {
        code: kernel::ErrorCode::Conflict,
        message: "Unit, position, manager, work location, business unit and grade move with an \
                  employment change."
            .to_owned(),
        details,
    })
}

pub(crate) fn validate(input: &EmployeeInput) -> Result<Validated, AppError> {
    let mut check = Check::default();
    let (birth_date, birth_date_hijri) = date_parts(input.birth_date.as_ref());
    let hire_date = input.hire_date.as_naive();
    if birth_date.is_some_and(|birth| birth >= hire_date) {
        check.fail("birth_date", "AFTER_HIRE_DATE");
    }
    let digits = |value: &str| value.trim().to_owned();
    let validated = Validated {
        employee_code: check.format("employee_code", &input.employee_code, trimmed, is_code),
        first_name_ar: check.text("first_name_ar", &input.first_name_ar, 100),
        second_name_ar: check.opt_text("second_name_ar", &input.second_name_ar, 100),
        third_name_ar: check.opt_text("third_name_ar", &input.third_name_ar, 100),
        family_name_ar: check.text("family_name_ar", &input.family_name_ar, 100),
        first_name_en: check.text("first_name_en", &input.first_name_en, 100),
        second_name_en: check.opt_text("second_name_en", &input.second_name_en, 100),
        third_name_en: check.opt_text("third_name_en", &input.third_name_en, 100),
        family_name_en: check.text("family_name_en", &input.family_name_en, 100),
        national_id: check.opt_format("national_id", &input.national_id, digits, is_national_id),
        iqama_number: check.opt_format("iqama_number", &input.iqama_number, digits, is_iqama),
        passport_number: check.opt_format(
            "passport_number",
            &input.passport_number,
            compact_upper,
            is_passport,
        ),
        iban: check.opt_format("iban", &input.iban, compact_upper, is_saudi_iban),
        nationality: check.format("nationality", &input.nationality, trimmed, is_country),
        gender: input.gender,
        birth_date,
        birth_date_hijri,
        mobile: check.opt_format("mobile", &input.mobile, compact_upper, is_mobile),
        hire_date,
        legal_entity_id: input.legal_entity_id,
        org_unit_id: input.org_unit_id.flatten(),
        position_id: input.position_id.flatten(),
        manager_id: input.manager_id.flatten(),
        business_unit_id: input.business_unit_id.flatten(),
        grade_id: input.grade_id.flatten(),
    };
    check.finish()?;
    Ok(validated)
}

/// (ciphertext, blind index) of one sealed column, both null when the value is absent.
type SealedPair = (Option<Vec<u8>>, Option<Vec<u8>>);

/// Writes (or clears) the four sealed column pairs of row `id`.
async fn write_sealed(
    tx: &mut TenantTx,
    keyring: Option<&Keyring>,
    id: Uuid,
    input: &Validated,
) -> Result<(), AppError> {
    let values: [(Sealed, &Option<String>); 4] = [
        (NATIONAL_ID, &input.national_id),
        (IQAMA, &input.iqama_number),
        (PASSPORT, &input.passport_number),
        (IBAN, &input.iban),
    ];
    let mut sealed: Vec<SealedPair> = Vec::with_capacity(4);
    for (column, value) in values {
        match value {
            Some(value) => {
                let keyring = crypto::keyring(keyring)?;
                let (ciphertext, index) = column.seal(keyring, tx, id, value).await?;
                sealed.push((Some(ciphertext), Some(index)));
            }
            None => sealed.push((None, None)),
        }
    }
    let [national, iqama, passport, iban] =
        <[_; 4]>::try_from(sealed).map_err(|_| AppError::internal())?;
    sqlx::query(
        "UPDATE employees SET national_id_enc = $3, national_id_bidx = $4, iqama_number_enc = $5, \
           iqama_number_bidx = $6, passport_number_enc = $7, passport_number_bidx = $8, iban_enc = $9, \
           iban_bidx = $10 \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(national.0)
    .bind(national.1)
    .bind(iqama.0)
    .bind(iqama.1)
    .bind(passport.0)
    .bind(passport.1)
    .bind(iban.0)
    .bind(iban.1)
    .execute(&mut **tx)
    .await
    .map_err(write_failed("write sealed employee fields", FIELDS))?;
    Ok(())
}

/// The four blind indexes of row `id` (to tell which identity values changed).
async fn sealed_indexes(tx: &mut TenantTx, id: Uuid) -> Result<[Option<Vec<u8>>; 4], AppError> {
    let row = sqlx::query(
        "SELECT national_id_bidx, iqama_number_bidx, passport_number_bidx, iban_bidx FROM employees \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read employee indexes"))?
    .ok_or_else(AppError::not_found)?;
    let read = |column: &str| -> Result<Option<Vec<u8>>, AppError> {
        row.try_get(column)
            .map_err(query_failed("read employee indexes"))
    };
    Ok([
        read("national_id_bidx")?,
        read("iqama_number_bidx")?,
        read("passport_number_bidx")?,
        read("iban_bidx")?,
    ])
}

macro_rules! columns {
    () => {
        "id, employee_code, first_name_ar, second_name_ar, third_name_ar, family_name_ar, first_name_en, \
         second_name_en, third_name_en, family_name_en, national_id_enc, iqama_number_enc, \
         passport_number_enc, iban_enc, nationality, gender, birth_date, birth_date_hijri, mobile, status, \
         hire_date, end_date, legal_entity_id, org_unit_id, position_id, manager_id, business_unit_id, grade_id, \
         created_at, updated_at"
    };
}

pub(crate) async fn find(
    tx: &mut TenantTx,
    keyring: Option<&Keyring>,
    id: Uuid,
    for_update: bool,
) -> Result<Option<Employee>, AppError> {
    let query = if for_update {
        sqlx::query(concat!(
            "SELECT ",
            columns!(),
            " FROM employees WHERE tenant_id = $1 AND id = $2 FOR UPDATE"
        ))
    } else {
        sqlx::query(concat!(
            "SELECT ",
            columns!(),
            " FROM employees WHERE tenant_id = $1 AND id = $2"
        ))
    };
    let Some(row) = query
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(query_failed("find employee"))?
    else {
        return Ok(None);
    };
    let sealed = |column: &str| -> Result<Option<Vec<u8>>, AppError> {
        row.try_get(column).map_err(query_failed("read employee"))
    };
    let national_enc = sealed("national_id_enc")?;
    let iqama_enc = sealed("iqama_number_enc")?;
    let passport_enc = sealed("passport_number_enc")?;
    let iban_enc = sealed("iban_enc")?;
    let mut employee = to_employee(&row).map_err(query_failed("read employee"))?;
    // Masked to their last 4 on every read (T-0116 s818-1, q818-1); the whole numbers only through the audited
    // reveals (`identity_numbers::reveal`, `payroll_details::reveal`) and the bank file.
    employee.national_id = NATIONAL_ID
        .open_opt(keyring, tx, id, national_enc.as_deref())
        .await?
        .as_deref()
        .map(mask);
    employee.iqama_number = IQAMA
        .open_opt(keyring, tx, id, iqama_enc.as_deref())
        .await?
        .as_deref()
        .map(mask);
    employee.passport_number = PASSPORT
        .open_opt(keyring, tx, id, passport_enc.as_deref())
        .await?
        .as_deref()
        .map(mask);
    employee.iban = IBAN
        .open_opt(keyring, tx, id, iban_enc.as_deref())
        .await?
        .as_deref()
        .map(mask);
    Ok(Some(employee))
}

/// The whole sealed numbers of an employee (server side only: every read of [`Employee`] masks them).
#[derive(Clone, Default, PartialEq, Eq)]
pub(crate) struct StoredNumbers {
    pub national_id: Option<String>,
    pub iqama_number: Option<String>,
    pub passport_number: Option<String>,
    pub iban: Option<String>,
}

/// The whole stored numbers of row `id`; `None` for an unknown id.
pub(crate) async fn stored_numbers(
    tx: &mut TenantTx,
    keyring: Option<&Keyring>,
    id: Uuid,
) -> Result<Option<StoredNumbers>, AppError> {
    let row = sqlx::query(
        "SELECT national_id_enc, iqama_number_enc, passport_number_enc, iban_enc FROM employees \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read employee numbers"))?;
    let Some(row) = row else {
        return Ok(None);
    };
    let sealed = |column: &str| -> Result<Option<Vec<u8>>, AppError> {
        row.try_get(column)
            .map_err(query_failed("read employee numbers"))
    };
    let (national, iqama, passport, iban) = (
        sealed("national_id_enc")?,
        sealed("iqama_number_enc")?,
        sealed("passport_number_enc")?,
        sealed("iban_enc")?,
    );
    Ok(Some(StoredNumbers {
        national_id: NATIONAL_ID
            .open_opt(keyring, tx, id, national.as_deref())
            .await?,
        iqama_number: IQAMA.open_opt(keyring, tx, id, iqama.as_deref()).await?,
        passport_number: PASSPORT
            .open_opt(keyring, tx, id, passport.as_deref())
            .await?,
        iban: IBAN.open_opt(keyring, tx, id, iban.as_deref()).await?,
    }))
}

pub(crate) fn full_name(parts: [Option<&str>; 4]) -> String {
    parts.into_iter().flatten().collect::<Vec<_>>().join(" ")
}

fn to_employee(row: &sqlx::postgres::PgRow) -> Result<Employee, sqlx::Error> {
    let first_name_ar: String = row.try_get("first_name_ar")?;
    let second_name_ar: Option<String> = row.try_get("second_name_ar")?;
    let third_name_ar: Option<String> = row.try_get("third_name_ar")?;
    let family_name_ar: String = row.try_get("family_name_ar")?;
    let first_name_en: String = row.try_get("first_name_en")?;
    let second_name_en: Option<String> = row.try_get("second_name_en")?;
    let third_name_en: Option<String> = row.try_get("third_name_en")?;
    let family_name_en: String = row.try_get("family_name_en")?;
    let status: String = row.try_get("status")?;
    let gender: String = row.try_get("gender")?;
    let hire_date: NaiveDate = row.try_get("hire_date")?;
    let end_date: Option<NaiveDate> = row.try_get("end_date")?;
    let created_at: DateTime<Utc> = row.try_get("created_at")?;
    let updated_at: DateTime<Utc> = row.try_get("updated_at")?;
    Ok(Employee {
        id: row.try_get("id")?,
        employee_code: row.try_get("employee_code")?,
        full_name_ar: full_name([
            Some(&first_name_ar),
            second_name_ar.as_deref(),
            third_name_ar.as_deref(),
            Some(&family_name_ar),
        ]),
        full_name_en: full_name([
            Some(&first_name_en),
            second_name_en.as_deref(),
            third_name_en.as_deref(),
            Some(&family_name_en),
        ]),
        first_name_ar,
        second_name_ar,
        third_name_ar,
        family_name_ar,
        first_name_en,
        second_name_en,
        third_name_en,
        family_name_en,
        national_id: None,
        iqama_number: None,
        passport_number: None,
        iban: None,
        nationality: row.try_get("nationality")?,
        gender: Gender::from_db(&gender),
        birth_date: recorded(row.try_get("birth_date")?, row.try_get("birth_date_hijri")?)?,
        mobile: row.try_get("mobile")?,
        status: EmployeeStatus::from_db(&status),
        hire_date: CivilDate::from_naive(hire_date),
        end_date: end_date.map(CivilDate::from_naive),
        legal_entity_id: row.try_get("legal_entity_id")?,
        org_unit_id: row.try_get("org_unit_id")?,
        position_id: row.try_get("position_id")?,
        manager_id: row.try_get("manager_id")?,
        business_unit_id: row.try_get("business_unit_id")?,
        grade_id: row.try_get("grade_id")?,
        created_at: Timestamp::from(created_at),
        updated_at: Timestamp::from(updated_at),
    })
}

fn to_summary(row: &sqlx::postgres::PgRow) -> Result<EmployeeSummary, sqlx::Error> {
    let name = |columns: [&str; 4]| -> Result<String, sqlx::Error> {
        let mut parts: Vec<Option<String>> = Vec::with_capacity(4);
        for column in columns {
            parts.push(row.try_get(column)?);
        }
        Ok(full_name([
            parts[0].as_deref(),
            parts[1].as_deref(),
            parts[2].as_deref(),
            parts[3].as_deref(),
        ]))
    };
    let status: String = row.try_get("status")?;
    let gender: String = row.try_get("gender")?;
    let hire_date: NaiveDate = row.try_get("hire_date")?;
    let end_date: Option<NaiveDate> = row.try_get("end_date")?;
    let contract_type: Option<String> = row.try_get("contract_type")?;
    let contract_end_date: Option<NaiveDate> = row.try_get("contract_end_date")?;
    let states: Vec<String> = row.try_get("states")?;
    let day = |column: &str| -> Result<Option<CivilDate>, sqlx::Error> {
        let day: Option<NaiveDate> = row.try_get(column)?;
        Ok(day.map(CivilDate::from_naive))
    };
    let manager_id: Option<Uuid> = row.try_get("manager_id")?;
    let manager_name = |column: &str| -> Result<Option<String>, sqlx::Error> {
        let name: String = row.try_get(column)?;
        Ok(manager_id.map(|_| name))
    };
    Ok(EmployeeSummary {
        id: row.try_get("id")?,
        employee_code: row.try_get("employee_code")?,
        full_name_ar: name([
            "first_name_ar",
            "second_name_ar",
            "third_name_ar",
            "family_name_ar",
        ])?,
        full_name_en: name([
            "first_name_en",
            "second_name_en",
            "third_name_en",
            "family_name_en",
        ])?,
        status: EmployeeStatus::from_db(&status),
        nationality: row.try_get("nationality")?,
        gender: Gender::from_db(&gender),
        hire_date: CivilDate::from_naive(hire_date),
        end_date: end_date.map(CivilDate::from_naive),
        legal_entity_id: row.try_get("legal_entity_id")?,
        org_unit_id: row.try_get("org_unit_id")?,
        org_unit_name_ar: row.try_get("org_unit_name_ar")?,
        org_unit_name_en: row.try_get("org_unit_name_en")?,
        position_id: row.try_get("position_id")?,
        position_title_ar: row.try_get("position_title_ar")?,
        position_title_en: row.try_get("position_title_en")?,
        manager_id,
        manager_name_ar: manager_name("manager_name_ar")?,
        manager_name_en: manager_name("manager_name_en")?,
        work_location_id: row.try_get("work_location_id")?,
        work_location_name_ar: row.try_get("work_location_name_ar")?,
        work_location_name_en: row.try_get("work_location_name_en")?,
        work_email: row.try_get("work_email")?,
        contract_type: contract_type.as_deref().map(ContractType::from_db),
        contract_end_date: contract_end_date.map(CivilDate::from_naive),
        custom_values: Vec::new(),
        employment_states: states
            .iter()
            .map(|state| EmploymentState::from_db(state))
            .collect::<Result<Vec<_>, _>>()?,
        probation_end_date: day("probation_end_date")?,
        id_expiry_date: day("id_expiry_date")?,
        passport_expiry_date: day("passport_expiry_date")?,
        has_iban: row.try_get("has_iban")?,
        has_user_account: row.try_get("has_user_account")?,
        // On request only: filled by `matching` for the columns asked for.
        id_number: None,
        passport_number: None,
        leaving_reason: None,
        mobile: None,
        personal_email: None,
        birth_date: None,
        business_unit_id: row.try_get("business_unit_id")?,
        business_unit_name_ar: row.try_get("business_unit_name_ar")?,
        business_unit_name_en: row.try_get("business_unit_name_en")?,
        grade_id: row.try_get("grade_id")?,
        grade_name_ar: row.try_get("grade_name_ar")?,
        grade_name_en: row.try_get("grade_name_en")?,
        area_id: row.try_get("area_id")?,
        area_name_ar: row.try_get("area_name_ar")?,
        area_name_en: row.try_get("area_name_en")?,
    })
}

/// Audited values: no identity numbers, no IBAN — only which of them changed.
fn snapshot(employee: &Employee, identity_changed: &[&str]) -> serde_json::Value {
    let mut value = serde_json::json!({
        "employee_code": employee.employee_code,
        "full_name_ar": employee.full_name_ar,
        "full_name_en": employee.full_name_en,
        "nationality": employee.nationality,
        "gender": employee.gender,
        "birth_date": employee.birth_date,
        "status": employee.status,
        "hire_date": employee.hire_date,
        "end_date": employee.end_date,
        "legal_entity_id": employee.legal_entity_id,
        "org_unit_id": employee.org_unit_id,
        "position_id": employee.position_id,
        "manager_id": employee.manager_id,
        "business_unit_id": employee.business_unit_id,
        "grade_id": employee.grade_id,
    });
    if !identity_changed.is_empty()
        && let Some(object) = value.as_object_mut()
    {
        object.insert(
            "identity_fields_changed".to_owned(),
            serde_json::json!(identity_changed),
        );
    }
    value
}

async fn record(
    tx: &mut TenantTx,
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    action: Action,
    id: Uuid,
    before: Option<serde_json::Value>,
    after: Option<serde_json::Value>,
) -> Result<(), AppError> {
    audit::record(
        tx,
        &Actor::from_principal(&ctx.caller.principal),
        meta,
        AuditEvent {
            action,
            entity_type: ENTITY_TYPE,
            entity_id: Some(id),
            before,
            after,
        },
    )
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A left-out placement field is not the same as null (T-0220).
    #[test]
    fn a_field_left_out_differs_from_null() {
        let parse = |placement: &str| -> EmployeeInput {
            serde_json::from_str(&format!(
                r#"{{"employee_code":"E-1","first_name_ar":"م","family_name_ar":"ت","first_name_en":"S",
                "family_name_en":"E","nationality":"SAU","gender":"MALE","hire_date":"2025-01-01",
                "legal_entity_id":"00000000-0000-0000-0000-000000000001"{placement}}}"#
            ))
            .unwrap()
        };
        let unit = Uuid::from_u128(2);
        let now = EmploymentPlacement {
            org_unit_id: Some(unit),
            ..EmploymentPlacement::default()
        };
        let left_out = parse("");
        assert_eq!(left_out.org_unit_id, None);
        assert!(refuse_moves(&left_out, &now).is_ok());
        let null = parse(r#","org_unit_id":null,"manager_id":null"#);
        assert_eq!(null.org_unit_id, Some(None));
        let error = refuse_moves(&null, &now).unwrap_err();
        assert_eq!(error.details.len(), 1, "the manager was empty already");
        assert_eq!(error.details[0].field, "org_unit_id");
        let same = parse(&format!(r#","org_unit_id":"{unit}""#));
        assert!(refuse_moves(&same, &now).is_ok());
    }

    #[test]
    fn every_sortable_column_has_its_key_in_the_sql() {
        use crate::employee_list::SortKind;
        for column in EmployeeColumn::ALL {
            let quoted = format!("'{}'", column.code());
            let (text, date) = (
                text_sort_key!().contains(&quoted),
                date_sort_key!().contains(&quoted),
            );
            match column.sort_kind() {
                Some(SortKind::Text) => assert!(text && !date, "{quoted}"),
                Some(SortKind::Date) => assert!(date && !text, "{quoted}"),
                None => assert!(!text && !date, "{quoted}"),
            }
        }
    }

    #[test]
    fn a_page_cursor_belongs_to_its_order() {
        let by_hire = EmployeeSort::parse("sort", Some("HIRE_DATE"), true).unwrap();
        let by_name = EmployeeSort::parse("sort", Some("NAME_AR"), false).unwrap();
        let sorted = encode_cursor(
            &format!("{SORTED_CURSOR}{}.50", sort_text(by_hire.unwrap())),
            Uuid::nil(),
        )
        .unwrap();
        let sorted = sorted.next_cursor().unwrap().to_owned();
        assert_eq!(
            ListStart::of(Some(&sorted), by_hire).unwrap(),
            ListStart::Skip(50)
        );
        for other in [by_name, None] {
            let error = ListStart::of(Some(&sorted), other).unwrap_err();
            assert_eq!(error.details[0].field, "cursor");
        }
        let id = Uuid::now_v7();
        let keyset = encode_cursor("E-001", id).unwrap();
        let keyset = keyset.next_cursor().unwrap().to_owned();
        assert_eq!(
            ListStart::of(Some(&keyset), None).unwrap(),
            ListStart::After("E-001".into(), id)
        );
        assert!(ListStart::of(Some(&keyset), by_hire).is_err());
        assert_eq!(ListStart::of(None, by_hire).unwrap(), ListStart::First);
    }
}
