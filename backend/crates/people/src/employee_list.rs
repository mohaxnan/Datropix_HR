//! THE registry of the employee list (card T-0239): its columns, its derived employment states and
//! its quick filters, so that the screen, the count cards, the saved views and the Excel file all
//! read one definition.
//!
//! Adding a column = one line in [`columns!`] plus its arm in [`EmployeeColumn::value`] (the
//! compiler points at the missing arm). A column says which right it needs ([`ColumnNeed`]); a
//! column the reader may not see is refused (403), never sent empty. Adding a filter = one field of
//! [`EmployeeListParams`] / [`crate::employees::EmployeeFilter`] plus one line in the list's SQL
//! (`employees::FILTERED`), which the list, the counts and the file share.

use std::collections::HashSet;

use chrono::NaiveDate;
use kernel::{AppError, CivilDate};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::common::{db_text, field_error};
use crate::contracts::ContractType;
use crate::custom_fields::ListQuery;
use crate::employees::{EmployeeFilter, EmployeeStatus, EmployeeSummary, Gender};

/// An employee hired within this many days (today included) is NEW.
pub const NEW_DAYS: i32 = 30;
/// The window of the expiring-documents filter and card when none is given.
pub const DEFAULT_EXPIRY_DAYS: u32 = 30;
/// The longest window of the expiring-documents filter.
pub const MAX_EXPIRY_DAYS: u32 = 365;

/// What an employee's dates say about him today (Saudi time). Derived on every read from the
/// status, the hire date, the last working day and the latest contract; never stored. Every
/// employee is either ACTIVE or TERMINATED; NEW, PROBATION and NOTICE come on top of ACTIVE
/// (a NEW employee is usually also on PROBATION).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EmploymentState {
    /// At work: status ACTIVE, or the last working day is today or later.
    Active,
    /// At work and hired within the last 30 days (today included).
    New,
    /// At work and the probation end of the latest contract is today or later.
    Probation,
    /// The last working day is set and is today or later: resignation or termination pending.
    Notice,
    /// Not at work: the last working day has passed (or the employee is inactive without one).
    Terminated,
}

db_text!(EmploymentState {
    Active => "ACTIVE",
    New => "NEW",
    Probation => "PROBATION",
    Notice => "NOTICE",
    Terminated => "TERMINATED",
});

/// Which documents a document-expiry filter looks at; none = any of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ExpiryDocument {
    /// The end of the latest (fixed-term) contract.
    Contract,
    /// The national ID or the iqama (the latest expiry on file).
    Id,
    Passport,
}

db_text!(ExpiryDocument {
    Contract => "CONTRACT",
    Id => "ID",
    Passport => "PASSPORT",
});

/// How a document-expiry filter compares the expiry with today.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DocumentExpiry {
    /// Expired before today.
    Expired,
    /// Expires between today and today + `expiry_within_days`.
    Expiring,
    /// Either: expires on or before today + `expiry_within_days`.
    ExpiredOrExpiring,
}

db_text!(DocumentExpiry {
    Expired => "EXPIRED",
    Expiring => "EXPIRING",
    ExpiredOrExpiring => "EXPIRED_OR_EXPIRING",
});

/// Whether the payment details (IBAN) are on file. A stored IBAN was checked for its form when it
/// was entered; there is no bank verification to filter by (yet).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PaymentDetails {
    Present,
    Missing,
}

db_text!(PaymentDetails {
    Present => "PRESENT",
    Missing => "MISSING",
});

/// Whether the employee is linked to a user of the system. A user exists only after the person
/// signed in once (an invite is accepted after a sign-in), so NONE = never signed in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum UserAccount {
    Linked,
    None,
}

db_text!(UserAccount {
    Linked => "LINKED",
    None => "NONE",
});

/// Which right a column needs beside reading the employee in the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColumnNeed {
    /// Whoever may read the employee in the list.
    List,
    /// `people.personal.read` (mobile, personal e-mail, birth date).
    Personal,
    /// `people.employee.read` for the whole company: what the employee file shows only to such a
    /// reader (identity numbers, the reason of leaving).
    CompanyFile,
}

/// The value of one cell, before the screen or the file formats it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ColumnValue {
    Empty,
    Text(String),
    Date(NaiveDate),
    /// The display name is read by the caller (legal entities belong to tenancy).
    LegalEntity(Uuid),
}

macro_rules! columns {
    ($($variant:ident = $code:literal, $header:literal, $width:literal, $need:ident;)+) => {
        /// A column of the employee list (screen, saved views, Excel). The codes are stable: saved
        /// views and the web store them.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum EmployeeColumn { $($variant),+ }

        impl EmployeeColumn {
            pub const ALL: &'static [EmployeeColumn] = &[$(EmployeeColumn::$variant),+];

            pub const fn code(self) -> &'static str {
                match self { $(EmployeeColumn::$variant => $code),+ }
            }

            /// The Arabic header of the column in the file.
            pub const fn header_ar(self) -> &'static str {
                match self { $(EmployeeColumn::$variant => $header),+ }
            }

            /// The width of the column in the file (characters).
            pub const fn width(self) -> f64 {
                match self { $(EmployeeColumn::$variant => $width),+ }
            }

            pub const fn need(self) -> ColumnNeed {
                match self { $(EmployeeColumn::$variant => ColumnNeed::$need),+ }
            }
        }
    };
}

columns! {
    EmployeeCode = "EMPLOYEE_CODE", "الرقم الوظيفي", 14.0, List;
    NameAr = "NAME_AR", "الاسم", 32.0, List;
    NameEn = "NAME_EN", "الاسم بالإنجليزية", 32.0, List;
    Status = "STATUS", "الحالة", 14.0, List;
    EmploymentStates = "EMPLOYMENT_STATES", "الوضع الوظيفي", 22.0, List;
    LegalEntity = "LEGAL_ENTITY", "الكيان", 28.0, List;
    OrgUnit = "ORG_UNIT", "الإدارة", 26.0, List;
    Position = "POSITION", "المسمى الوظيفي", 26.0, List;
    Manager = "MANAGER", "المدير المباشر", 32.0, List;
    WorkLocation = "WORK_LOCATION", "مكان العمل", 24.0, List;
    BusinessUnit = "BUSINESS_UNIT", "وحدة العمل", 24.0, List;
    Grade = "GRADE", "الدرجة", 16.0, List;
    Area = "AREA", "المنطقة", 20.0, List;
    Nationality = "NATIONALITY", "الجنسية", 10.0, List;
    Gender = "GENDER", "الجنس", 10.0, List;
    HireDate = "HIRE_DATE", "تاريخ المباشرة", 14.0, List;
    EndDate = "END_DATE", "آخر يوم عمل", 14.0, List;
    ContractType = "CONTRACT_TYPE", "نوع العقد", 14.0, List;
    ContractEnd = "CONTRACT_END", "نهاية العقد", 14.0, List;
    ProbationEnd = "PROBATION_END", "نهاية فترة التجربة", 16.0, List;
    WorkEmail = "WORK_EMAIL", "بريد العمل", 32.0, List;
    IdExpiry = "ID_EXPIRY", "انتهاء الهوية / الإقامة", 18.0, List;
    PassportExpiry = "PASSPORT_EXPIRY", "انتهاء الجواز", 14.0, List;
    PaymentDetails = "PAYMENT_DETAILS", "بيانات الدفع", 14.0, List;
    UserAccount = "USER_ACCOUNT", "حساب المستخدم", 14.0, List;
    IdNumber = "ID_NUMBER", "رقم الهوية / الإقامة", 16.0, CompanyFile;
    PassportNumber = "PASSPORT_NUMBER", "رقم الجواز", 14.0, CompanyFile;
    LeavingReason = "LEAVING_REASON", "سبب ترك العمل", 30.0, CompanyFile;
    Mobile = "MOBILE", "الجوال", 16.0, Personal;
    PersonalEmail = "PERSONAL_EMAIL", "البريد الشخصي", 32.0, Personal;
    BirthDate = "BIRTH_DATE", "تاريخ الميلاد", 14.0, Personal;
}

impl EmployeeColumn {
    /// The column of `code`, if any.
    pub fn of_code(code: &str) -> Option<EmployeeColumn> {
        EmployeeColumn::ALL
            .iter()
            .copied()
            .find(|column| column.code() == code)
    }

    /// Filled only when asked for (it needs a right beyond the list, or a decryption).
    pub const fn on_request(self) -> bool {
        !matches!(self.need(), ColumnNeed::List)
    }

    /// The cell of `person` in this column.
    pub fn value(self, person: &EmployeeSummary) -> ColumnValue {
        let text = |value: &Option<String>| {
            value
                .as_ref()
                .map_or(ColumnValue::Empty, |value| ColumnValue::Text(value.clone()))
        };
        let date = |day: Option<CivilDate>| {
            day.map_or(ColumnValue::Empty, |day| ColumnValue::Date(day.as_naive()))
        };
        let word = |word: &str| ColumnValue::Text(word.to_owned());
        match self {
            EmployeeColumn::EmployeeCode => word(&person.employee_code),
            EmployeeColumn::NameAr => word(&person.full_name_ar),
            EmployeeColumn::NameEn => word(&person.full_name_en),
            EmployeeColumn::Status => word(status_word(person.status)),
            EmployeeColumn::EmploymentStates => {
                if person.employment_states.is_empty() {
                    ColumnValue::Empty
                } else {
                    let words: Vec<&str> = person
                        .employment_states
                        .iter()
                        .map(|state| state_word(*state))
                        .collect();
                    ColumnValue::Text(words.join("، "))
                }
            }
            EmployeeColumn::LegalEntity => ColumnValue::LegalEntity(person.legal_entity_id),
            EmployeeColumn::OrgUnit => text(&person.org_unit_name_ar),
            EmployeeColumn::Position => text(&person.position_title_ar),
            EmployeeColumn::Manager => text(&person.manager_name_ar),
            EmployeeColumn::WorkLocation => text(&person.work_location_name_ar),
            EmployeeColumn::BusinessUnit => text(&person.business_unit_name_ar),
            EmployeeColumn::Grade => text(&person.grade_name_ar),
            EmployeeColumn::Area => text(&person.area_name_ar),
            EmployeeColumn::Nationality => word(&person.nationality),
            EmployeeColumn::Gender => word(match person.gender {
                Gender::Male => "ذكر",
                Gender::Female => "أنثى",
            }),
            EmployeeColumn::HireDate => date(Some(person.hire_date)),
            EmployeeColumn::EndDate => date(person.end_date),
            EmployeeColumn::ContractType => {
                person.contract_type.map_or(ColumnValue::Empty, |kind| {
                    word(match kind {
                        ContractType::Fixed => "محدد المدة",
                        ContractType::Indefinite => "غير محدد المدة",
                    })
                })
            }
            EmployeeColumn::ContractEnd => date(person.contract_end_date),
            EmployeeColumn::ProbationEnd => date(person.probation_end_date),
            EmployeeColumn::WorkEmail => text(&person.work_email),
            EmployeeColumn::IdExpiry => date(person.id_expiry_date),
            EmployeeColumn::PassportExpiry => date(person.passport_expiry_date),
            EmployeeColumn::PaymentDetails => word(if person.has_iban {
                "مسجلة"
            } else {
                "غير مسجلة"
            }),
            EmployeeColumn::UserAccount => word(if person.has_user_account {
                "مرتبط"
            } else {
                "لا يوجد"
            }),
            EmployeeColumn::IdNumber => text(&person.id_number),
            EmployeeColumn::PassportNumber => text(&person.passport_number),
            EmployeeColumn::LeavingReason => text(&person.leaving_reason),
            EmployeeColumn::Mobile => text(&person.mobile),
            EmployeeColumn::PersonalEmail => text(&person.personal_email),
            EmployeeColumn::BirthDate => date(person.birth_date.map(|born| born.civil_date())),
        }
    }
}

/// How a column orders the list: by its text or by its date. Columns without one cannot sort.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortKind {
    Text,
    Date,
}

impl EmployeeColumn {
    /// How this column orders the list (`None` = it cannot). Each column with a kind has its key in
    /// the list's SQL (`employees::TEXT_SORT_KEY` / `DATE_SORT_KEY`; a test holds both together).
    pub const fn sort_kind(self) -> Option<SortKind> {
        match self {
            EmployeeColumn::EmployeeCode
            | EmployeeColumn::NameAr
            | EmployeeColumn::NameEn
            | EmployeeColumn::Status
            | EmployeeColumn::OrgUnit
            | EmployeeColumn::Position
            | EmployeeColumn::Manager
            | EmployeeColumn::WorkLocation
            | EmployeeColumn::BusinessUnit
            | EmployeeColumn::Grade
            | EmployeeColumn::Area
            | EmployeeColumn::Nationality
            | EmployeeColumn::Gender
            | EmployeeColumn::ContractType
            | EmployeeColumn::WorkEmail => Some(SortKind::Text),
            EmployeeColumn::HireDate
            | EmployeeColumn::EndDate
            | EmployeeColumn::ContractEnd
            | EmployeeColumn::ProbationEnd
            | EmployeeColumn::IdExpiry
            | EmployeeColumn::PassportExpiry => Some(SortKind::Date),
            // Several values, an id, a yes/no, or data beyond the list: never an order (an order
            // by a hidden value would tell it).
            EmployeeColumn::EmploymentStates
            | EmployeeColumn::LegalEntity
            | EmployeeColumn::PaymentDetails
            | EmployeeColumn::UserAccount
            | EmployeeColumn::IdNumber
            | EmployeeColumn::PassportNumber
            | EmployeeColumn::LeavingReason
            | EmployeeColumn::Mobile
            | EmployeeColumn::PersonalEmail
            | EmployeeColumn::BirthDate => None,
        }
    }
}

/// The order of the list: a column that can sort, either way. Ties (and empty values, always
/// last) fall back to the employee code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EmployeeSort {
    pub column: EmployeeColumn,
    pub descending: bool,
}

impl EmployeeSort {
    /// The order `code` names (`None` = the default, by employee code). 400 on `field`
    /// INVALID_VALUE for an unknown code or a column that cannot sort.
    pub fn parse(
        field: &str,
        code: Option<&str>,
        descending: bool,
    ) -> Result<Option<EmployeeSort>, AppError> {
        let Some(code) = code.map(str::trim).filter(|code| !code.is_empty()) else {
            return Ok(None);
        };
        let column = EmployeeColumn::of_code(code)
            .filter(|column| column.sort_kind().is_some())
            .ok_or_else(|| AppError::validation(vec![field_error(field, "INVALID_VALUE")]))?;
        Ok(Some(EmployeeSort { column, descending }))
    }

    /// The default order (employee code, ascending) pages by keyset; any other by position.
    pub fn is_default(self) -> bool {
        self.column == EmployeeColumn::EmployeeCode && !self.descending
    }
}

/// The comma-separated codes of `columns` (field `field`), in that order. 400 INVALID_VALUE for an
/// unknown code, DUPLICATE for a repeated one; empty text = no column.
pub fn parse_columns(field: &str, columns: Option<&str>) -> Result<Vec<EmployeeColumn>, AppError> {
    let Some(text) = columns.map(str::trim).filter(|text| !text.is_empty()) else {
        return Ok(Vec::new());
    };
    let codes: Vec<&str> = text.split(',').map(str::trim).collect();
    columns_of(field, &codes)
}

/// The columns of `codes`, in that order; 400 on `field` as [`parse_columns`].
pub fn columns_of<S: AsRef<str>>(
    field: &str,
    codes: &[S],
) -> Result<Vec<EmployeeColumn>, AppError> {
    let mut chosen = Vec::with_capacity(codes.len());
    let mut seen = HashSet::new();
    for code in codes {
        let column = EmployeeColumn::of_code(code.as_ref())
            .ok_or_else(|| AppError::validation(vec![field_error(field, "INVALID_VALUE")]))?;
        if !seen.insert(column) {
            return Err(AppError::validation(vec![field_error(field, "DUPLICATE")]));
        }
        chosen.push(column);
    }
    Ok(chosen)
}

pub fn status_word(status: EmployeeStatus) -> &'static str {
    match status {
        EmployeeStatus::Active => "على رأس العمل",
        EmployeeStatus::Inactive => "انتهت خدمته",
    }
}

pub fn state_word(state: EmploymentState) -> &'static str {
    match state {
        EmploymentState::Active => "على رأس العمل",
        EmploymentState::New => "موظف جديد",
        EmploymentState::Probation => "تحت التجربة",
        EmploymentState::Notice => "في فترة الإشعار",
        EmploymentState::Terminated => "منتهية خدماته",
    }
}

/// The filters of the employee list as one request names them (also what a saved view stores):
/// every one optional, all combined with AND. The same names as the list's query parameters.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct EmployeeListParams {
    /// Part of a name or of the employee code. Never stored in a saved view.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub q: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub legal_entity_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub org_unit_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<EmployeeStatus>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manager_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work_location_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nationality: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "openapi", schema(value_type = Option<String>, format = Date))]
    pub contract_end_from: Option<CivilDate>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "openapi", schema(value_type = Option<String>, format = Date))]
    pub contract_end_to: Option<CivilDate>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub employment_state: Option<EmploymentState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub document_expiry: Option<DocumentExpiry>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expiry_document: Option<ExpiryDocument>,
    /// 1–365, default 30.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expiry_within_days: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payment_details: Option<PaymentDetails>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contract_type: Option<ContractType>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "openapi", schema(value_type = Option<String>, format = Date))]
    pub hire_date_from: Option<CivilDate>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "openapi", schema(value_type = Option<String>, format = Date))]
    pub hire_date_to: Option<CivilDate>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_account: Option<UserAccount>,
    /// A JSON array of `FieldCondition` (T-0238).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_filters: Option<String>,
    /// Comma-separated ids of the company's own fields (T-0238).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_columns: Option<String>,
    /// T-0249.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub business_unit_id: Option<Uuid>,
    /// T-0249.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grade_id: Option<Uuid>,
    /// T-0249 S2.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub area_id: Option<Uuid>,
}

impl EmployeeListParams {
    /// The list filter these parameters name; `columns` = the columns to fill (codes, comma-separated).
    /// 400 on the parameter that cannot be read.
    pub fn into_filter(self, columns: Option<&str>) -> Result<EmployeeFilter, AppError> {
        let custom = ListQuery::parse(
            self.custom_filters.as_deref(),
            self.custom_columns.as_deref(),
        )?;
        Ok(EmployeeFilter {
            q: self.q,
            legal_entity_id: self.legal_entity_id,
            org_unit_id: self.org_unit_id,
            status: self.status,
            position_id: self.position_id,
            manager_id: self.manager_id,
            work_location_id: self.work_location_id,
            nationality: self.nationality,
            contract_end_from: self.contract_end_from,
            contract_end_to: self.contract_end_to,
            employment_state: self.employment_state,
            document_expiry: self.document_expiry,
            expiry_document: self.expiry_document,
            expiry_within_days: self.expiry_within_days,
            payment_details: self.payment_details,
            contract_type: self.contract_type,
            hire_date_from: self.hire_date_from,
            hire_date_to: self.hire_date_to,
            group_id: self.group_id,
            user_account: self.user_account,
            custom,
            columns: parse_columns("columns", columns)?,
            sort: None,
            business_unit_id: self.business_unit_id,
            grade_id: self.grade_id,
            area_id: self.area_id,
        })
    }
}

/// How many employees each quick filter finds today among those the other filters find, counted
/// within the reader's reach only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EmployeeCounts {
    /// Everybody the filters find.
    pub all: i64,
    /// At work (ACTIVE).
    pub active: i64,
    pub new: i64,
    pub probation: i64,
    pub notice: i64,
    /// Not at work any more (TERMINATED).
    pub terminated: i64,
    /// At work, with a contract, ID / iqama or passport expired or expiring within
    /// `expiry_within_days` (default 30).
    pub documents: i64,
    /// At work and never signed in (no user linked).
    pub without_user_account: i64,
    /// True when the reader may read only some employees: the others are not counted.
    pub limited: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_unique_and_found_again() {
        let mut seen = HashSet::new();
        for column in EmployeeColumn::ALL {
            assert!(seen.insert(column.code()), "{}", column.code());
            assert_eq!(EmployeeColumn::of_code(column.code()), Some(*column));
            assert!(!column.header_ar().is_empty());
            assert!(column.width() > 0.0);
        }
    }

    #[test]
    fn personal_and_identity_columns_need_more_than_the_list() {
        for column in [
            EmployeeColumn::Mobile,
            EmployeeColumn::PersonalEmail,
            EmployeeColumn::BirthDate,
        ] {
            assert_eq!(column.need(), ColumnNeed::Personal);
            assert!(column.on_request());
        }
        for column in [
            EmployeeColumn::IdNumber,
            EmployeeColumn::PassportNumber,
            EmployeeColumn::LeavingReason,
        ] {
            assert_eq!(column.need(), ColumnNeed::CompanyFile);
        }
        assert!(!EmployeeColumn::IdExpiry.on_request());
    }

    #[test]
    fn columns_parse_in_order_and_refuse_unknown_or_repeated_codes() {
        assert_eq!(
            parse_columns("columns", Some(" MOBILE ,NAME_AR")).unwrap(),
            [EmployeeColumn::Mobile, EmployeeColumn::NameAr]
        );
        assert!(parse_columns("columns", None).unwrap().is_empty());
        for (text, code) in [
            ("NAME_AR,IBAN", "INVALID_VALUE"),
            ("BASIC_SALARY", "INVALID_VALUE"),
            ("NAME_AR,", "INVALID_VALUE"),
            ("NAME_AR,NAME_AR", "DUPLICATE"),
        ] {
            let error = parse_columns("columns", Some(text)).unwrap_err();
            assert_eq!(error.details[0].code, code, "{text}");
        }
    }

    #[test]
    fn only_plain_list_columns_sort() {
        let sort = EmployeeSort::parse("sort", Some(" HIRE_DATE "), true)
            .unwrap()
            .unwrap();
        assert_eq!(sort.column, EmployeeColumn::HireDate);
        assert!(sort.descending && !sort.is_default());
        assert!(EmployeeSort::parse("sort", None, true).unwrap().is_none());
        assert!(
            EmployeeSort::parse("sort", Some("EMPLOYEE_CODE"), false)
                .unwrap()
                .unwrap()
                .is_default()
        );
        for code in ["MOBILE", "ID_NUMBER", "EMPLOYMENT_STATES", "BASIC_SALARY"] {
            let error = EmployeeSort::parse("sort", Some(code), false).unwrap_err();
            assert_eq!(error.details[0].code, "INVALID_VALUE", "{code}");
        }
        for column in EmployeeColumn::ALL {
            if column.on_request() {
                assert_eq!(column.sort_kind(), None, "{column:?}");
            }
        }
    }

    #[test]
    fn states_have_their_stored_words() {
        for state in [
            EmploymentState::Active,
            EmploymentState::New,
            EmploymentState::Probation,
            EmploymentState::Notice,
            EmploymentState::Terminated,
        ] {
            assert_eq!(EmploymentState::from_db(state.db_value()).unwrap(), state);
            assert!(!state_word(state).is_empty());
        }
    }

    #[test]
    fn saved_params_keep_only_what_is_set() {
        let params = EmployeeListParams {
            employment_state: Some(EmploymentState::Probation),
            expiry_within_days: Some(60),
            ..EmployeeListParams::default()
        };
        let stored = serde_json::to_value(&params).unwrap();
        assert_eq!(
            stored,
            serde_json::json!({"employment_state": "PROBATION", "expiry_within_days": 60})
        );
        let back: EmployeeListParams = serde_json::from_value(stored).unwrap();
        assert_eq!(back, params);
        assert!(
            serde_json::from_value::<EmployeeListParams>(serde_json::json!({"salary": 1})).is_err()
        );
    }
}
