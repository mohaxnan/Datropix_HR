//! The company's own employee fields (T-0238): definitions, the value of each field per employee, and
//! the ONE query that finds employees by those values.
//!
//! Every rule of a custom field lives here, once:
//! - [`CustomFieldType`] is the registry of types: which tests a filter may use ([`CustomFieldType::accepts`]), how
//!   a value is checked and stored ([`CustomFieldType::store`]), read back ([`CustomFieldType::load`]) and shown as
//!   text ([`display_ar`]). A new type = one variant and its arms in these four.
//! - [`CustomFieldCategory`] is the rights resolver: a PERSONAL field is read and written with the rights of
//!   home and family data (`people.personal.*`, T-0200), a JOB field with those of the employee file
//!   (`people.employee.*`). [`Rights::of`] reads the caller's rights once; every reader asks it.
//! - [`employees_matching`] is the one query that finds employees by values: the employee list, its
//!   Excel file and the groups of T-0172 call it. A new use = one call.
//!
//! The type of a field never changes (the runtime roles cannot even UPDATE the column). A choice that
//! somebody holds cannot be removed. A field that holds values is archived, never deleted: the foreign
//! key of the values has no cascade, so the database refuses silent loss as well. Defining fields
//! needs `people.employee.write` (the right of the company's people settings).

use std::collections::{BTreeMap, HashMap, HashSet};

use access::{Caller, Permission};
use audit::{Action, Actor, AuditEvent, RequestMeta};
use db::TenantTx;
use kernel::{AppError, CivilDate, ErrorCode};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use crate::common::{
    Check, conflict, db_text, field_error, like_pattern, query_failed, required_nullable,
    write_failed,
};
use crate::personal::{self, Section, Touch};
use crate::{Ctx, EMPLOYEE_READ, EMPLOYEE_WRITE, PERSONAL_READ, PERSONAL_WRITE};

pub const FIELD_CREATE: Action = Action::new("people.custom_field.create");
pub const FIELD_UPDATE: Action = Action::new("people.custom_field.update");
pub const FIELD_ARCHIVE: Action = Action::new("people.custom_field.archive");
pub const FIELD_RESTORE: Action = Action::new("people.custom_field.restore");
pub const FIELD_DELETE: Action = Action::new("people.custom_field.delete");
/// A change of JOB values of one employee (before/after values). PERSONAL values are audited as
/// `people.personal.update` with the changed field ids only, like the rest of the private file.
pub const VALUES_UPDATE: Action = Action::new("people.custom_field_value.update");

const LABEL_MAX: usize = 100;
const TEXT_MAX: usize = 500;
const OPTIONS_MAX: usize = 100;
/// Values written in one call.
const VALUES_MAX: usize = 100;
/// Conditions of one list filter or group.
pub const CONDITIONS_MAX: usize = 10;
/// Custom columns of one list or file.
pub const COLUMNS_MAX: usize = 20;
/// A number is decimal text (no floats on the wire): at most this many digits before the point ...
const NUMBER_DIGITS: usize = 12;
/// ... and this many after it. 15 significant digits stay exact as a JSON number.
const NUMBER_DECIMALS: usize = 3;
const LAST_POSITION: i32 = 1000;
/// Constraint-name fragment → API field.
const FIELDS: &[(&str, &str)] = &[("label_ar", "label_ar"), ("label_en", "label_en")];

// --- the registry of types ----------------------------------------------------------------------

/// The type of a field; fixed once the field exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CustomFieldType {
    Text,
    Number,
    Date,
    SingleChoice,
    MultiChoice,
    YesNo,
}

db_text!(CustomFieldType {
    Text => "TEXT",
    Number => "NUMBER",
    Date => "DATE",
    SingleChoice => "SINGLE_CHOICE",
    MultiChoice => "MULTI_CHOICE",
    YesNo => "YES_NO",
});

impl CustomFieldType {
    /// Only a choice field has choices.
    pub const fn has_options(self) -> bool {
        matches!(
            self,
            CustomFieldType::SingleChoice | CustomFieldType::MultiChoice
        )
    }

    /// Whether a filter or group condition may use `test` on a field of this type.
    pub const fn accepts(self, test: CustomFieldTest) -> bool {
        match test {
            CustomFieldTest::Set | CustomFieldTest::NotSet => true,
            CustomFieldTest::Contains => matches!(self, CustomFieldType::Text),
            CustomFieldTest::Between => {
                matches!(self, CustomFieldType::Number | CustomFieldType::Date)
            }
            CustomFieldTest::AnyOf => self.has_options(),
            CustomFieldTest::Is => matches!(self, CustomFieldType::YesNo),
        }
    }

    /// The stored JSON of a value of this type; a field error on `field` when the value does not fit
    /// (exactly the member of the type is set; choices are ids of `options`).
    fn store(
        self,
        data: &CustomFieldValue,
        options: &[CustomFieldOption],
        check: &mut Check,
        field: &str,
    ) -> Option<Value> {
        let members = [
            data.text.is_some(),
            data.number.is_some(),
            data.date.is_some(),
            data.option_ids.is_some(),
            data.yes.is_some(),
        ];
        let own = match self {
            CustomFieldType::Text => 0,
            CustomFieldType::Number => 1,
            CustomFieldType::Date => 2,
            CustomFieldType::SingleChoice | CustomFieldType::MultiChoice => 3,
            CustomFieldType::YesNo => 4,
        };
        if members
            .iter()
            .enumerate()
            .any(|(index, set)| *set != (index == own))
        {
            check.fail(field, "NOT_FOR_TYPE");
            return None;
        }
        let stored = match self {
            CustomFieldType::Text => {
                let text = data.text.as_deref().unwrap_or_default().trim();
                (!text.is_empty() && text.chars().count() <= TEXT_MAX)
                    .then(|| Value::String(text.to_owned()))
            }
            CustomFieldType::Number => data
                .number
                .as_deref()
                .and_then(parse_number)
                .and_then(serde_json::Number::from_f64)
                .map(Value::Number),
            CustomFieldType::Date => data.date.map(|day| Value::String(day.to_string())),
            CustomFieldType::SingleChoice => match data.option_ids.as_deref() {
                Some([one]) if options.iter().any(|option| &option.id == one) => {
                    Some(Value::String(one.clone()))
                }
                _ => None,
            },
            CustomFieldType::MultiChoice => {
                let chosen = data.option_ids.as_deref().unwrap_or_default();
                let known = chosen
                    .iter()
                    .all(|id| options.iter().any(|option| &option.id == id));
                let unique = chosen.iter().collect::<HashSet<_>>().len() == chosen.len();
                (!chosen.is_empty() && known && unique).then(|| {
                    // Stored in the order of the choices, so the same choice set is the same value.
                    Value::Array(
                        options
                            .iter()
                            .filter(|option| chosen.contains(&option.id))
                            .map(|option| Value::String(option.id.clone()))
                            .collect(),
                    )
                })
            }
            CustomFieldType::YesNo => data.yes.map(Value::Bool),
        };
        if stored.is_none() {
            check.fail(field, "INVALID_VALUE");
        }
        stored
    }

    /// The value of a stored JSON; `None` for one that does not fit the type (never written by the api).
    fn load(self, value: &Value) -> Option<CustomFieldValue> {
        let mut data = CustomFieldValue::default();
        match (self, value) {
            (CustomFieldType::Text, Value::String(text)) => data.text = Some(text.clone()),
            (CustomFieldType::Number, Value::Number(number)) => {
                data.number = number.as_f64().map(|number| number.to_string());
            }
            (CustomFieldType::Date, Value::String(day)) => data.date = day.parse().ok(),
            (CustomFieldType::SingleChoice, Value::String(id)) => {
                data.option_ids = Some(vec![id.clone()])
            }
            (CustomFieldType::MultiChoice, Value::Array(ids)) => {
                data.option_ids = Some(
                    ids.iter()
                        .filter_map(|id| id.as_str().map(str::to_owned))
                        .collect(),
                );
            }
            (CustomFieldType::YesNo, Value::Bool(yes)) => data.yes = Some(*yes),
            _ => return None,
        }
        (data != CustomFieldValue::default()).then_some(data)
    }
}

/// Who may see and change the values of a field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CustomFieldCategory {
    /// Personal data: `people.personal.read` / `people.personal.write`.
    Personal,
    /// Company and job data: `people.employee.read` / `people.employee.write`.
    Job,
}

db_text!(CustomFieldCategory {
    Personal => "PERSONAL",
    Job => "JOB",
});

impl CustomFieldCategory {
    /// The right that reads values of this category (whole company).
    pub const fn read_permission(self) -> Permission {
        match self {
            CustomFieldCategory::Personal => PERSONAL_READ,
            CustomFieldCategory::Job => EMPLOYEE_READ,
        }
    }

    /// The right that writes values of this category (whole company).
    pub const fn write_permission(self) -> Permission {
        match self {
            CustomFieldCategory::Personal => PERSONAL_WRITE,
            CustomFieldCategory::Job => EMPLOYEE_WRITE,
        }
    }
}

/// What the caller may do with values, by category. Made only from a caller ([`Rights::of`]) or, for
/// a system reader that decides by itself (groups), [`Rights::everything`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rights {
    read_job: bool,
    read_personal: bool,
    write_job: bool,
    write_personal: bool,
}

impl Rights {
    /// The caller's rights for the whole company (people rights are never narrower than that).
    pub async fn of(caller: &Caller<'_>, tx: &mut TenantTx) -> Result<Rights, AppError> {
        Ok(Rights {
            read_job: holds(caller, tx, CustomFieldCategory::Job.read_permission()).await?,
            read_personal: holds(caller, tx, CustomFieldCategory::Personal.read_permission())
                .await?,
            write_job: holds(caller, tx, CustomFieldCategory::Job.write_permission()).await?,
            write_personal: holds(caller, tx, CustomFieldCategory::Personal.write_permission())
                .await?,
        })
    }

    /// No right at all: for a reader that asks nothing of custom fields.
    pub const fn none() -> Rights {
        Rights {
            read_job: false,
            read_personal: false,
            write_job: false,
            write_personal: false,
        }
    }

    /// For code that applies the company's own rules (a group's conditions), not a person's view.
    pub const fn everything() -> Rights {
        Rights {
            read_job: true,
            read_personal: true,
            write_job: true,
            write_personal: true,
        }
    }

    pub const fn may_read(self, category: CustomFieldCategory) -> bool {
        match category {
            CustomFieldCategory::Personal => self.read_personal,
            CustomFieldCategory::Job => self.read_job,
        }
    }

    pub const fn may_write(self, category: CustomFieldCategory) -> bool {
        match category {
            CustomFieldCategory::Personal => self.write_personal,
            CustomFieldCategory::Job => self.write_job,
        }
    }
}

async fn holds(
    caller: &Caller<'_>,
    tx: &mut TenantTx,
    permission: Permission,
) -> Result<bool, AppError> {
    match caller.require(tx, permission).await {
        Ok(()) => Ok(true),
        Err(error) if matches!(error.code, ErrorCode::Forbidden) => Ok(false),
        Err(error) => Err(error),
    }
}

fn forbidden() -> AppError {
    AppError::new(
        ErrorCode::Forbidden,
        "You may not see or change the values of this field.",
    )
}

// --- wire types ---------------------------------------------------------------------------------

/// One choice of a choice field. The id is given by the server and never changes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct CustomFieldOption {
    pub id: String,
    pub label_ar: String,
    pub label_en: String,
}

/// A choice as sent: without `id` it is new; with it, an existing choice (its labels may change).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct CustomFieldOptionInput {
    #[serde(default)]
    pub id: Option<String>,
    /// 1–100 characters.
    pub label_ar: String,
    /// 1–100 characters.
    pub label_en: String,
}

/// A new field.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct CustomFieldInput {
    /// Fixed after creation.
    pub field_type: CustomFieldType,
    pub category: CustomFieldCategory,
    /// 1–100 characters, unique in the company.
    pub label_ar: String,
    /// 1–100 characters, unique in the company.
    pub label_en: String,
    #[serde(default)]
    pub required: bool,
    /// 1–1000; omitted = after the last field.
    #[serde(default)]
    pub position: Option<i32>,
    /// Choice fields only: 1–100 choices, labels unique within the field.
    #[serde(default)]
    pub options: Vec<CustomFieldOptionInput>,
}

/// Every writable part of a field, with the version the person saw.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct CustomFieldUpdate {
    /// Must be the field's type: 400 TYPE_LOCKED otherwise.
    pub field_type: CustomFieldType,
    /// Must be the field's category: 400 CATEGORY_LOCKED otherwise.
    pub category: CustomFieldCategory,
    pub label_ar: String,
    pub label_en: String,
    pub required: bool,
    /// 1–1000.
    pub position: i32,
    /// The whole list: existing choices with their `id`, new ones without. Leaving out a choice that an
    /// employee holds is 409 OPTION_IN_USE.
    #[serde(default)]
    pub options: Vec<CustomFieldOptionInput>,
    pub expected_version: i32,
}

/// A field of the company.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct CustomField {
    pub id: Uuid,
    pub field_type: CustomFieldType,
    pub category: CustomFieldCategory,
    pub label_ar: String,
    pub label_en: String,
    pub required: bool,
    pub position: i32,
    pub options: Vec<CustomFieldOption>,
    /// Hidden from the file, the list and the filters; its values are kept.
    pub archived: bool,
    /// How many employees hold a value; null for a PERSONAL field when the reader lacks
    /// `people.personal.read` (the count itself tells something about people).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub value_count: Option<i64>,
    pub version: i32,
}

/// The company's fields by position (archived ones last, when asked for).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct CustomFieldList {
    pub items: Vec<CustomField>,
}

/// What a delete did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CustomFieldRemoval {
    /// Nobody held a value: the field is gone.
    Deleted,
    /// Values exist: the field is hidden and can be restored.
    Archived,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct CustomFieldDeletion {
    pub result: CustomFieldRemoval,
}

/// A value: exactly the member of the field's type is set (`option_ids`: one id for a single choice,
/// one or more for a multi choice).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct CustomFieldValue {
    /// TEXT: 1–500 characters.
    #[serde(default)]
    pub text: Option<String>,
    /// NUMBER as decimal text: an optional `-`, 1–12 digits, optionally `.` and 1–3 digits.
    #[serde(default)]
    pub number: Option<String>,
    /// DATE.
    #[serde(default)]
    pub date: Option<CivilDate>,
    /// SINGLE_CHOICE / MULTI_CHOICE.
    #[serde(default)]
    pub option_ids: Option<Vec<String>>,
    /// YES_NO.
    #[serde(default)]
    pub yes: Option<bool>,
}

/// One field of an employee's file, with its value.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EmployeeCustomField {
    pub field_id: Uuid,
    pub field_type: CustomFieldType,
    pub category: CustomFieldCategory,
    pub label_ar: String,
    pub label_en: String,
    pub required: bool,
    pub position: i32,
    pub options: Vec<CustomFieldOption>,
    /// Null = empty.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub value: Option<CustomFieldValue>,
    /// Of the value; 0 = never set (send it back as `expected_version`).
    pub version: i32,
}

/// The fields of an employee the caller may read (PERSONAL ones only with `people.personal.read`).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EmployeeCustomFields {
    pub items: Vec<EmployeeCustomField>,
    /// Required fields among `items` without a value.
    pub missing_required: Vec<Uuid>,
}

/// One value to write.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct CustomFieldValueInput {
    pub field_id: Uuid,
    /// Null clears the value (refused for a required field).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    #[serde(deserialize_with = "required_nullable")]
    pub value: Option<CustomFieldValue>,
    /// The `version` the person saw (0 = it was empty); omitted = no check.
    #[serde(default)]
    pub expected_version: Option<i32>,
}

/// Values to write; fields not named stay as they are.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct CustomFieldValuesInput {
    /// 1–100 values, each field once.
    pub values: Vec<CustomFieldValueInput>,
}

/// How a condition tests a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CustomFieldTest {
    /// TEXT holds `text` (case does not matter).
    Contains,
    /// NUMBER within `number_from`..`number_to`, DATE within `date_from`..`date_to` (each end optional,
    /// at least one given; both ends included).
    Between,
    /// A choice field holds one of `option_ids`.
    AnyOf,
    /// YES_NO equals `yes`.
    Is,
    /// Any value.
    Set,
    /// No value.
    NotSet,
}

impl CustomFieldTest {
    const fn code(self) -> &'static str {
        match self {
            CustomFieldTest::Contains => "CONTAINS",
            CustomFieldTest::Between => "BETWEEN",
            CustomFieldTest::AnyOf => "ANY_OF",
            CustomFieldTest::Is => "IS",
            CustomFieldTest::Set => "SET",
            CustomFieldTest::NotSet => "NOT_SET",
        }
    }
}

/// One condition on a field's value: of the employee list's filter (`custom_filters`, a JSON array)
/// and of a group (T-0172). Only the members of its `test` are read.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct CustomFieldCondition {
    pub field_id: Uuid,
    pub test: CustomFieldTest,
    /// CONTAINS: 1–100 characters.
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub number_from: Option<String>,
    #[serde(default)]
    pub number_to: Option<String>,
    #[serde(default)]
    pub date_from: Option<CivilDate>,
    #[serde(default)]
    pub date_to: Option<CivilDate>,
    /// ANY_OF: 1–100 choice ids of the field.
    #[serde(default)]
    pub option_ids: Option<Vec<String>>,
    /// IS.
    #[serde(default)]
    pub yes: Option<bool>,
}

/// The value of a chosen column of the employee list; null = empty.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EmployeeCustomValue {
    pub field_id: Uuid,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub value: Option<CustomFieldValue>,
}

// --- definitions --------------------------------------------------------------------------------

/// Needs `people.employee.read`. Archived fields only with `include_archived`. The count of values of a
/// PERSONAL field only for a reader with `people.personal.read`.
pub async fn list(ctx: &Ctx<'_>, include_archived: bool) -> Result<CustomFieldList, AppError> {
    let mut tx = ctx.begin(EMPLOYEE_READ).await?;
    let rights = Rights::of(ctx.caller, &mut tx).await?;
    let items = definitions(&mut tx, None, include_archived)
        .await?
        .into_iter()
        .map(|field| shown(field, rights))
        .collect();
    tx.commit().await?;
    Ok(CustomFieldList { items })
}

/// The field as a reader with `rights` may see it: no count of values of a PERSONAL field without the
/// personal-data right.
fn shown(mut field: CustomField, rights: Rights) -> CustomField {
    if !rights.may_read(field.category) {
        field.value_count = None;
    }
    field
}

/// Defining, changing, archiving or restoring a PERSONAL field needs `people.personal.write` as well
/// (q575-1): whoever shapes a field of personal data must hold the right on that data. Returns the rights.
async fn may_define(
    ctx: &Ctx<'_>,
    tx: &mut TenantTx,
    category: CustomFieldCategory,
) -> Result<Rights, AppError> {
    let rights = Rights::of(ctx.caller, tx).await?;
    if category == CustomFieldCategory::Personal && !rights.may_write(category) {
        return Err(forbidden());
    }
    Ok(rights)
}

/// Needs `people.employee.write`. 409 DUPLICATE on a label. Audited.
pub async fn create(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    input: &CustomFieldInput,
) -> Result<CustomField, AppError> {
    let mut tx = ctx.begin(EMPLOYEE_WRITE).await?;
    let rights = may_define(ctx, &mut tx, input.category).await?;
    let mut check = Check::default();
    let label_ar = check.text("label_ar", &input.label_ar, LABEL_MAX);
    let label_en = check.text("label_en", &input.label_en, LABEL_MAX);
    if input
        .position
        .is_some_and(|position| !(1..=LAST_POSITION).contains(&position))
    {
        check.fail("position", "INVALID_VALUE");
    }
    let options = checked_options(&mut check, input.field_type, &input.options, &[]);
    check.finish()?;
    let position = match input.position {
        Some(position) => position,
        None => next_position(&mut tx).await?,
    };
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO employee_field_definitions (tenant_id, field_type, category, label_ar, label_en, required, \
           position, options) VALUES ($1, $2, $3, $4, $5, $6, $7, $8) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(input.field_type.db_value())
    .bind(input.category.db_value())
    .bind(&label_ar)
    .bind(&label_en)
    .bind(input.required)
    .bind(position)
    .bind(json!(options))
    .fetch_one(&mut *tx)
    .await
    .map_err(write_failed("create custom field", FIELDS))?;
    let after = find(&mut tx, id).await?;
    record(
        &mut tx,
        ctx,
        meta,
        FIELD_CREATE,
        id,
        None,
        Some(snapshot(&after)),
    )
    .await?;
    tx.commit().await?;
    Ok(shown(after, rights))
}

/// Replaces every writable part. Needs `people.employee.write`. 404 unknown field; 409
/// `expected_version` STALE_VERSION; 400 `field_type` TYPE_LOCKED / `category` CATEGORY_LOCKED; 409 `options` OPTION_IN_USE when a
/// left-out choice is held by an employee; 409 `options` FIELD_USED_BY_GROUP when an employee group reads it (T-0240).
/// Audited when something changes.
pub async fn update(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &CustomFieldUpdate,
) -> Result<CustomField, AppError> {
    let mut tx = ctx.begin(EMPLOYEE_WRITE).await?;
    let before = lock(&mut tx, id, input.expected_version).await?;
    let rights = may_define(ctx, &mut tx, before.category).await?;
    let mut check = Check::default();
    if input.field_type != before.field_type {
        check.fail("field_type", "TYPE_LOCKED");
    }
    // Moving values between personal and job data would hand them to other readers (q575-1).
    if input.category != before.category {
        check.fail("category", "CATEGORY_LOCKED");
    }
    let label_ar = check.text("label_ar", &input.label_ar, LABEL_MAX);
    let label_en = check.text("label_en", &input.label_en, LABEL_MAX);
    if !(1..=LAST_POSITION).contains(&input.position) {
        check.fail("position", "INVALID_VALUE");
    }
    let options = checked_options(
        &mut check,
        before.field_type,
        &input.options,
        &before.options,
    );
    check.finish()?;
    let removed: Vec<String> = before
        .options
        .iter()
        .filter(|old| !options.iter().any(|kept| kept.id == old.id))
        .map(|old| old.id.clone())
        .collect();
    if !removed.is_empty() {
        crate::groups::uses::refuse_if_groups_read(&mut tx, "options", id, Some(&removed)).await?;
        let in_use: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM employee_field_values \
               WHERE tenant_id = $1 AND field_id = $2 AND value ?| $3)",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .bind(&removed)
        .fetch_one(&mut *tx)
        .await
        .map_err(query_failed("find held choices"))?;
        if in_use {
            return Err(conflict(
                "options",
                "OPTION_IN_USE",
                "A choice you left out is held by an employee. Keep it or change those values first.",
            ));
        }
    }
    sqlx::query(
        "UPDATE employee_field_definitions SET label_ar = $3, label_en = $4, required = $5, \
           position = $6, options = $7, \
           version = CASE WHEN (label_ar, label_en, required, position, options) \
                               IS DISTINCT FROM ($3, $4, $5, $6, $7) THEN version + 1 ELSE version END \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(&label_ar)
    .bind(&label_en)
    .bind(input.required)
    .bind(input.position)
    .bind(json!(options))
    .execute(&mut *tx)
    .await
    .map_err(write_failed("update custom field", FIELDS))?;
    let after = find(&mut tx, id).await?;
    if after.version != before.version {
        let (old, new) = (snapshot(&before), snapshot(&after));
        record(&mut tx, ctx, meta, FIELD_UPDATE, id, Some(old), Some(new)).await?;
    }
    tx.commit().await?;
    Ok(shown(after, rights))
}

/// Deletes a field nobody holds a value of; archives one with values (never loses a value). Needs
/// `people.employee.write`. 404 unknown field; 409 `expected_version` STALE_VERSION; 409 `id` FIELD_USED_BY_GROUP
/// while an employee group reads the field (T-0240). Audited.
pub async fn delete(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    id: Uuid,
    expected_version: i32,
) -> Result<CustomFieldDeletion, AppError> {
    let mut tx = ctx.begin(EMPLOYEE_WRITE).await?;
    let before = lock(&mut tx, id, expected_version).await?;
    may_define(ctx, &mut tx, before.category).await?;
    crate::groups::uses::refuse_if_groups_read(&mut tx, "id", id, None).await?;
    let result = if before.value_count == Some(0) {
        // The foreign key of the values refuses this when a value came in meanwhile.
        sqlx::query("DELETE FROM employee_field_definitions WHERE tenant_id = $1 AND id = $2")
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(write_failed("delete custom field", &[]))?;
        record(
            &mut tx,
            ctx,
            meta,
            FIELD_DELETE,
            id,
            Some(snapshot(&before)),
            None,
        )
        .await?;
        CustomFieldRemoval::Deleted
    } else {
        set_archived(&mut tx, id, true).await?;
        let after = find(&mut tx, id).await?;
        let (old, new) = (snapshot(&before), snapshot(&after));
        record(&mut tx, ctx, meta, FIELD_ARCHIVE, id, Some(old), Some(new)).await?;
        CustomFieldRemoval::Archived
    };
    tx.commit().await?;
    Ok(CustomFieldDeletion { result })
}

/// Shows an archived field again, with its values. Needs `people.employee.write`. 404 unknown
/// field; 409 `expected_version` STALE_VERSION. An active field stays as it is. Audited.
pub async fn restore(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    id: Uuid,
    expected_version: i32,
) -> Result<CustomField, AppError> {
    let mut tx = ctx.begin(EMPLOYEE_WRITE).await?;
    let before = lock(&mut tx, id, expected_version).await?;
    let rights = may_define(ctx, &mut tx, before.category).await?;
    if !before.archived {
        tx.commit().await?;
        return Ok(shown(before, rights));
    }
    set_archived(&mut tx, id, false).await?;
    let after = find(&mut tx, id).await?;
    let (old, new) = (snapshot(&before), snapshot(&after));
    record(&mut tx, ctx, meta, FIELD_RESTORE, id, Some(old), Some(new)).await?;
    tx.commit().await?;
    Ok(shown(after, rights))
}

async fn set_archived(tx: &mut TenantTx, id: Uuid, archived: bool) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE employee_field_definitions \
         SET archived_at = CASE WHEN $3 THEN now() END, version = version + 1 \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(archived)
    .execute(&mut **tx)
    .await
    .map_err(write_failed("archive custom field", &[]))?;
    Ok(())
}

/// The field, locked, when the person saw its present version.
async fn lock(tx: &mut TenantTx, id: Uuid, expected_version: i32) -> Result<CustomField, AppError> {
    let version: Option<i32> = sqlx::query_scalar(
        "SELECT version FROM employee_field_definitions WHERE tenant_id = $1 AND id = $2 FOR UPDATE",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("lock custom field"))?;
    match version {
        None => Err(AppError::not_found()),
        Some(version) if version != expected_version => Err(stale(
            "expected_version",
            "This field was changed since you read it. Read it again.",
        )),
        Some(_) => find(tx, id).await,
    }
}

fn stale(field: &str, message: &str) -> AppError {
    conflict(field, "STALE_VERSION", message)
}

async fn next_position(tx: &mut TenantTx) -> Result<i32, AppError> {
    let last: i32 = sqlx::query_scalar(
        "SELECT COALESCE(max(position), 0) FROM employee_field_definitions WHERE tenant_id = $1",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("find last custom field"))?;
    Ok((last + 1).min(LAST_POSITION))
}

/// The choices as stored: known ids kept, new ones get an id. Errors on `options` / `options[i].*`.
fn checked_options(
    check: &mut Check,
    field_type: CustomFieldType,
    given: &[CustomFieldOptionInput],
    stored: &[CustomFieldOption],
) -> Vec<CustomFieldOption> {
    if !field_type.has_options() {
        if !given.is_empty() {
            check.fail("options", "NOT_FOR_TYPE");
        }
        return Vec::new();
    }
    if given.is_empty() || given.len() > OPTIONS_MAX {
        check.fail("options", "INVALID_VALUE");
    }
    let mut seen_ids = HashSet::new();
    let mut seen_ar = HashSet::new();
    let mut seen_en = HashSet::new();
    let mut options = Vec::with_capacity(given.len());
    for (index, option) in given.iter().enumerate() {
        let label_ar = check.text(
            &format!("options[{index}].label_ar"),
            &option.label_ar,
            LABEL_MAX,
        );
        let label_en = check.text(
            &format!("options[{index}].label_en"),
            &option.label_en,
            LABEL_MAX,
        );
        let new_ar = seen_ar.insert(label_ar.to_lowercase());
        let new_en = seen_en.insert(label_en.to_lowercase());
        if !new_ar || !new_en {
            check.fail(&format!("options[{index}]"), "DUPLICATE");
        }
        let id = match &option.id {
            Some(id) if stored.iter().any(|old| &old.id == id) => id.clone(),
            Some(_) => {
                check.fail(&format!("options[{index}].id"), "NOT_FOUND");
                continue;
            }
            None => Uuid::now_v7().to_string(),
        };
        if !seen_ids.insert(id.clone()) {
            check.fail(&format!("options[{index}].id"), "DUPLICATE");
        }
        options.push(CustomFieldOption {
            id,
            label_ar,
            label_en,
        });
    }
    options
}

async fn find(tx: &mut TenantTx, id: Uuid) -> Result<CustomField, AppError> {
    definitions(tx, Some(std::slice::from_ref(&id)), true)
        .await?
        .pop()
        .ok_or_else(AppError::not_found)
}

/// The fields `ids` names (all without), by position; archived ones only with `include_archived`,
/// after the others.
pub async fn definitions(
    tx: &mut TenantTx,
    ids: Option<&[Uuid]>,
    include_archived: bool,
) -> Result<Vec<CustomField>, AppError> {
    let rows = sqlx::query(
        "SELECT d.id, d.field_type, d.category, d.label_ar, d.label_en, d.required, d.position, d.options, \
           d.archived_at IS NOT NULL AS archived, d.version, \
           (SELECT count(*) FROM employee_field_values v \
              WHERE v.tenant_id = d.tenant_id AND v.field_id = d.id) AS value_count \
         FROM employee_field_definitions d \
         WHERE d.tenant_id = $1 AND ($2::uuid[] IS NULL OR d.id = ANY($2)) \
           AND ($3 OR d.archived_at IS NULL) \
         ORDER BY d.archived_at IS NOT NULL, d.position, d.label_ar, d.id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(ids)
    .bind(include_archived)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read custom fields"))?;
    rows.iter()
        .map(to_definition)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("read custom field"))
}

fn to_definition(row: &sqlx::postgres::PgRow) -> Result<CustomField, sqlx::Error> {
    let field_type: String = row.try_get("field_type")?;
    let category: String = row.try_get("category")?;
    let options: Value = row.try_get("options")?;
    Ok(CustomField {
        id: row.try_get("id")?,
        field_type: CustomFieldType::from_db(&field_type)?,
        category: CustomFieldCategory::from_db(&category)?,
        label_ar: row.try_get("label_ar")?,
        label_en: row.try_get("label_en")?,
        required: row.try_get("required")?,
        position: row.try_get("position")?,
        options: serde_json::from_value(options)
            .map_err(|error| sqlx::Error::Decode(Box::new(error)))?,
        archived: row.try_get("archived")?,
        value_count: row.try_get("value_count")?,
        version: row.try_get("version")?,
    })
}

/// Without the count of values (it is not a change of the field).
fn snapshot(field: &CustomField) -> Value {
    json!({
        "field_type": field.field_type,
        "category": field.category,
        "label_ar": field.label_ar,
        "label_en": field.label_en,
        "required": field.required,
        "position": field.position,
        "options": field.options,
        "archived": field.archived,
        "version": field.version,
    })
}

async fn record(
    tx: &mut TenantTx,
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    action: Action,
    id: Uuid,
    before: Option<Value>,
    after: Option<Value>,
) -> Result<(), AppError> {
    audit::record(
        tx,
        &Actor::from_principal(&ctx.caller.principal),
        meta,
        AuditEvent {
            action,
            entity_type: "custom_field",
            entity_id: Some(id),
            before,
            after,
        },
    )
    .await?;
    Ok(())
}

// --- values of one employee ---------------------------------------------------------------------

/// The active fields of an employee the caller may read, with their values. Needs
/// `people.employee.read`; PERSONAL fields need `people.personal.read` as well (left out without it).
/// 404 unknown employee. Reading PERSONAL values is audited like the rest of the private file.
pub async fn values(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
) -> Result<EmployeeCustomFields, AppError> {
    let mut tx = ctx.begin(EMPLOYEE_READ).await?;
    let rights = Rights::of(ctx.caller, &mut tx).await?;
    crate::employees::ensure_exists(&mut tx, employee_id).await?;
    let found = file_of(&mut tx, rights, employee_id).await?;
    if found
        .items
        .iter()
        .any(|item| item.category == CustomFieldCategory::Personal)
    {
        let touch = Touch::view(Section::CustomFields);
        personal::record(&mut tx, ctx, meta, employee_id, touch).await?;
    }
    tx.commit().await?;
    Ok(found)
}

/// Writes the named values; the others stay. Needs `people.employee.read` and, per field, the write
/// right of its category (403 otherwise). 404 unknown employee; 400 `values[i].field_id` NOT_FOUND
/// (unknown, archived or another company's field) / DUPLICATE, `values[i].value` NOT_FOR_TYPE /
/// INVALID_VALUE / REQUIRED; 409 `values[i].expected_version` STALE_VERSION. Audited when a value changes.
pub async fn update_values(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
    input: &CustomFieldValuesInput,
) -> Result<EmployeeCustomFields, AppError> {
    let mut tx = ctx.begin(EMPLOYEE_READ).await?;
    let rights = Rights::of(ctx.caller, &mut tx).await?;
    // One writer per employee at a time: versions and "set once" hold.
    crate::employees::lock(&mut tx, employee_id).await?;
    if input.values.is_empty() || input.values.len() > VALUES_MAX {
        return Err(AppError::validation(vec![field_error(
            "values",
            "INVALID_VALUE",
        )]));
    }
    let ids: Vec<Uuid> = input.values.iter().map(|value| value.field_id).collect();
    let fields: HashMap<Uuid, CustomField> = definitions(&mut tx, Some(ids.as_slice()), false)
        .await?
        .into_iter()
        .map(|field| (field.id, field))
        .collect();
    let stored = stored_values(&mut tx, &[employee_id], &ids).await?;
    let mut check = Check::default();
    let mut seen = HashSet::new();
    let mut writes: Vec<Change<'_>> = Vec::new();
    for (index, given) in input.values.iter().enumerate() {
        let at = |member: &str| format!("values[{index}].{member}");
        if !seen.insert(given.field_id) {
            check.fail(&at("field_id"), "DUPLICATE");
            continue;
        }
        let Some(field) = fields.get(&given.field_id) else {
            check.fail(&at("field_id"), "NOT_FOUND");
            continue;
        };
        if !rights.may_write(field.category) {
            return Err(forbidden());
        }
        let old = stored.get(&(employee_id, field.id)).cloned();
        let old_version = old.as_ref().map_or(0, |(_, version)| *version);
        if given
            .expected_version
            .is_some_and(|expected| expected != old_version)
        {
            return Err(stale(
                &at("expected_version"),
                "This value was changed since you read it. Read it again.",
            ));
        }
        let new = match &given.value {
            None if field.required => {
                check.fail(&at("value"), "REQUIRED");
                continue;
            }
            None => None,
            Some(data) => {
                match field
                    .field_type
                    .store(data, &field.options, &mut check, &at("value"))
                {
                    Some(value) => Some(value),
                    None => continue,
                }
            }
        };
        if new.as_ref() != old.as_ref().map(|(value, _)| value) {
            writes.push((field, new, old));
        }
    }
    check.finish()?;
    let mut job_before = BTreeMap::new();
    let mut job_after = BTreeMap::new();
    let mut personal_changed: Vec<String> = Vec::new();
    for (field, new, old) in &writes {
        write_value(&mut tx, employee_id, field.id, new.as_ref(), old.is_some()).await?;
        match field.category {
            CustomFieldCategory::Job => {
                job_before.insert(
                    field.id.to_string(),
                    old.as_ref().map(|(value, _)| value.clone()),
                );
                job_after.insert(field.id.to_string(), new.clone());
            }
            CustomFieldCategory::Personal => personal_changed.push(field.id.to_string()),
        }
    }
    if !job_after.is_empty() {
        audit::record(
            &mut tx,
            &Actor::from_principal(&ctx.caller.principal),
            meta,
            AuditEvent {
                action: VALUES_UPDATE,
                entity_type: "employee",
                entity_id: Some(employee_id),
                before: Some(json!({ "custom_fields": job_before })),
                after: Some(json!({ "custom_fields": job_after })),
            },
        )
        .await?;
    }
    if !personal_changed.is_empty() {
        let changed: Vec<&str> = personal_changed.iter().map(String::as_str).collect();
        let touch = Touch {
            action: personal::UPDATE,
            section: Section::CustomFields,
            row: None,
            changed: &changed,
        };
        personal::record(&mut tx, ctx, meta, employee_id, touch).await?;
    }
    let found = file_of(&mut tx, rights, employee_id).await?;
    tx.commit().await?;
    Ok(found)
}

/// A value to write: the field, the new JSON (None = clear) and the stored JSON with its version.
type Change<'a> = (&'a CustomField, Option<Value>, Option<(Value, i32)>);

/// Stored values by (employee, field): the JSON and its version.
type Stored = HashMap<(Uuid, Uuid), (Value, i32)>;

async fn write_value(
    tx: &mut TenantTx,
    employee_id: Uuid,
    field_id: Uuid,
    value: Option<&Value>,
    exists: bool,
) -> Result<(), AppError> {
    let tenant: Uuid = *tx.tenant().tenant_id.as_uuid();
    let done = match (value, exists) {
        (None, _) => sqlx::query(
            "DELETE FROM employee_field_values WHERE tenant_id = $1 AND employee_id = $2 AND field_id = $3",
        )
        .bind(tenant)
        .bind(employee_id)
        .bind(field_id)
        .execute(&mut **tx)
        .await,
        (Some(value), false) => sqlx::query(
            "INSERT INTO employee_field_values (tenant_id, employee_id, field_id, value) VALUES ($1, $2, $3, $4)",
        )
        .bind(tenant)
        .bind(employee_id)
        .bind(field_id)
        .bind(value)
        .execute(&mut **tx)
        .await,
        (Some(value), true) => sqlx::query(
            "UPDATE employee_field_values SET value = $4, version = version + 1 \
             WHERE tenant_id = $1 AND employee_id = $2 AND field_id = $3",
        )
        .bind(tenant)
        .bind(employee_id)
        .bind(field_id)
        .bind(value)
        .execute(&mut **tx)
        .await,
    };
    done.map(|_| ())
        .map_err(write_failed("write custom field value", &[]))
}

/// The active fields of one employee that `rights` may read, with values.
async fn file_of(
    tx: &mut TenantTx,
    rights: Rights,
    employee_id: Uuid,
) -> Result<EmployeeCustomFields, AppError> {
    let fields: Vec<CustomField> = definitions(tx, None, false)
        .await?
        .into_iter()
        .filter(|field| rights.may_read(field.category))
        .collect();
    let ids: Vec<Uuid> = fields.iter().map(|field| field.id).collect();
    let stored = stored_values(tx, &[employee_id], &ids).await?;
    let mut missing_required = Vec::new();
    let items = fields
        .into_iter()
        .map(|field| {
            let held = stored.get(&(employee_id, field.id));
            let value = held.and_then(|(value, _)| field.field_type.load(value));
            if field.required && value.is_none() {
                missing_required.push(field.id);
            }
            EmployeeCustomField {
                field_id: field.id,
                field_type: field.field_type,
                category: field.category,
                label_ar: field.label_ar,
                label_en: field.label_en,
                required: field.required,
                position: field.position,
                options: field.options,
                value,
                version: held.map_or(0, |(_, version)| *version),
            }
        })
        .collect();
    Ok(EmployeeCustomFields {
        items,
        missing_required,
    })
}

/// Stored values (JSON, version) of `employees` × `fields`.
async fn stored_values(
    tx: &mut TenantTx,
    employees: &[Uuid],
    fields: &[Uuid],
) -> Result<Stored, AppError> {
    if employees.is_empty() || fields.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = sqlx::query(
        "SELECT employee_id, field_id, value, version FROM employee_field_values \
         WHERE tenant_id = $1 AND employee_id = ANY($2) AND field_id = ANY($3)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employees)
    .bind(fields)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read custom field values"))?;
    let mut found = HashMap::with_capacity(rows.len());
    for row in &rows {
        let key: (Uuid, Uuid) = (
            row.try_get("employee_id")
                .map_err(query_failed("read value"))?,
            row.try_get("field_id")
                .map_err(query_failed("read value"))?,
        );
        let value: Value = row.try_get("value").map_err(query_failed("read value"))?;
        let version: i32 = row.try_get("version").map_err(query_failed("read value"))?;
        found.insert(key, (value, version));
    }
    Ok(found)
}

// --- many employees: the list, its file, groups -------------------------------------------------

/// The typed values of `field_id` for `employees` (an employee without a value is not in the map).
/// No permission check: for code that applies the company's own rules (T-0172 groups) or has checked
/// the reader's rights with [`Rights`]. An unknown or archived field = an empty map.
pub async fn values_of(
    tx: &mut TenantTx,
    field_id: Uuid,
    employees: &[Uuid],
) -> Result<HashMap<Uuid, CustomFieldValue>, AppError> {
    let Some(field) = definitions(tx, Some(std::slice::from_ref(&field_id)), false)
        .await?
        .pop()
    else {
        return Ok(HashMap::new());
    };
    Ok(stored_values(tx, employees, &[field_id])
        .await?
        .into_iter()
        .filter_map(|((employee, _), (value, _))| {
            field.field_type.load(&value).map(|data| (employee, data))
        })
        .collect())
}

/// Every employee of the company (former ones too) whose values meet all `conditions`; 400 for a
/// condition that does not fit its field. No permission check: T-0172 groups apply the company's own
/// rules with it; a person's list goes through [`ListQuery::check`] first.
pub async fn employees_matching(
    tx: &mut TenantTx,
    conditions: &[CustomFieldCondition],
) -> Result<Vec<Uuid>, AppError> {
    let checked = check_conditions(tx, Rights::everything(), conditions, "conditions").await?;
    matching_ids(tx, &checked).await
}

/// What the employee list asks of custom fields: conditions and the columns to send.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ListQuery {
    pub conditions: Vec<CustomFieldCondition>,
    pub columns: Vec<Uuid>,
}

/// A [`ListQuery`] checked against the reader's rights: the ids its conditions allow (None = no
/// condition) and the fields of its columns, in order.
#[derive(Debug, Clone, Default)]
pub struct CheckedList {
    pub allowed: Option<Vec<Uuid>>,
    pub columns: Vec<CustomField>,
}

impl ListQuery {
    /// `custom_filters` (a JSON array of [`CustomFieldCondition`]) and `custom_columns` (comma-separated
    /// field ids) of a list request; 400 on the parameter that cannot be read.
    pub fn parse(filters: Option<&str>, columns: Option<&str>) -> Result<ListQuery, AppError> {
        let conditions = match filters.map(str::trim).filter(|text| !text.is_empty()) {
            None => Vec::new(),
            Some(text) => serde_json::from_str(text).map_err(|_| {
                AppError::validation(vec![field_error("custom_filters", "INVALID_FORMAT")])
            })?,
        };
        let columns = match columns.map(str::trim).filter(|text| !text.is_empty()) {
            None => Vec::new(),
            Some(text) => text
                .split(',')
                .map(|id| id.trim().parse::<Uuid>())
                .collect::<Result<Vec<_>, _>>()
                .map_err(|_| {
                    AppError::validation(vec![field_error("custom_columns", "INVALID_FORMAT")])
                })?,
        };
        Ok(ListQuery {
            conditions,
            columns,
        })
    }

    pub fn is_empty(&self) -> bool {
        self.conditions.is_empty() && self.columns.is_empty()
    }

    /// 403 when a condition or column names a field whose category the reader may not read (never a
    /// silent empty column); 400 for an unknown or archived field, a repeated column, too many.
    pub async fn check(&self, tx: &mut TenantTx, rights: Rights) -> Result<CheckedList, AppError> {
        if self.is_empty() {
            return Ok(CheckedList::default());
        }
        if self.columns.len() > COLUMNS_MAX {
            return Err(AppError::validation(vec![field_error(
                "custom_columns",
                "TOO_MANY",
            )]));
        }
        if self.columns.iter().collect::<HashSet<_>>().len() != self.columns.len() {
            return Err(AppError::validation(vec![field_error(
                "custom_columns",
                "DUPLICATE",
            )]));
        }
        let found: HashMap<Uuid, CustomField> =
            definitions(tx, Some(self.columns.as_slice()), false)
                .await?
                .into_iter()
                .map(|field| (field.id, field))
                .collect();
        let mut columns = Vec::with_capacity(self.columns.len());
        for id in &self.columns {
            let field = found.get(id).ok_or_else(|| {
                AppError::validation(vec![field_error("custom_columns", "NOT_FOUND")])
            })?;
            if !rights.may_read(field.category) {
                return Err(forbidden());
            }
            columns.push(field.clone());
        }
        let allowed = if self.conditions.is_empty() {
            None
        } else {
            let checked = check_conditions(tx, rights, &self.conditions, "custom_filters").await?;
            Some(matching_ids(tx, &checked).await?)
        };
        Ok(CheckedList { allowed, columns })
    }
}

impl CheckedList {
    /// The chosen columns' values of `employees`, in column order per employee.
    pub async fn values(
        &self,
        tx: &mut TenantTx,
        employees: &[Uuid],
    ) -> Result<HashMap<Uuid, Vec<EmployeeCustomValue>>, AppError> {
        if self.columns.is_empty() {
            return Ok(HashMap::new());
        }
        let ids: Vec<Uuid> = self.columns.iter().map(|field| field.id).collect();
        let stored = stored_values(tx, employees, &ids).await?;
        Ok(employees
            .iter()
            .map(|employee| {
                let row = self
                    .columns
                    .iter()
                    .map(|field| EmployeeCustomValue {
                        field_id: field.id,
                        value: stored
                            .get(&(*employee, field.id))
                            .and_then(|(value, _)| field.field_type.load(value)),
                    })
                    .collect();
                (*employee, row)
            })
            .collect())
    }
}

/// A number as typed: an optional `-`, 1–12 digits, optionally `.` and 1–3 digits. `None` otherwise.
pub fn parse_number(text: &str) -> Option<f64> {
    let digits = text.strip_prefix('-').unwrap_or(text);
    let (whole, part) = match digits.split_once('.') {
        Some((whole, part)) => (whole, Some(part)),
        None => (digits, None),
    };
    let all_digits = |value: &str, max: usize| {
        (1..=max).contains(&value.len()) && value.bytes().all(|byte| byte.is_ascii_digit())
    };
    let fits = all_digits(whole, NUMBER_DIGITS)
        && part.is_none_or(|part| all_digits(part, NUMBER_DECIMALS));
    fits.then(|| text.parse().ok()).flatten()
}

/// A value as Arabic text for a file (choices by their Arabic label).
pub fn display_ar(field: &CustomField, value: Option<&CustomFieldValue>) -> Option<String> {
    let value = value?;
    let choice = |id: &String| {
        field
            .options
            .iter()
            .find(|option| &option.id == id)
            .map(|option| option.label_ar.clone())
    };
    match field.field_type {
        CustomFieldType::Text => value.text.clone(),
        CustomFieldType::Number => value.number.clone(),
        CustomFieldType::Date => value.date.map(|day| day.to_string()),
        CustomFieldType::SingleChoice | CustomFieldType::MultiChoice => value
            .option_ids
            .as_ref()
            .map(|ids| ids.iter().filter_map(choice).collect::<Vec<_>>().join("، ")),
        CustomFieldType::YesNo => value
            .yes
            .map(|yes| String::from(if yes { "نعم" } else { "لا" })),
    }
}

/// A condition in the shape the matching query reads (`jsonb_to_recordset`).
#[derive(Debug, Clone, Serialize)]
struct Checked {
    field_id: Uuid,
    test: &'static str,
    pattern: Option<String>,
    number_from: Option<f64>,
    number_to: Option<f64>,
    date_from: Option<String>,
    date_to: Option<String>,
    option_ids: Vec<String>,
    yes: Option<bool>,
}

async fn check_conditions(
    tx: &mut TenantTx,
    rights: Rights,
    conditions: &[CustomFieldCondition],
    name: &str,
) -> Result<Vec<Checked>, AppError> {
    if conditions.len() > CONDITIONS_MAX {
        return Err(AppError::validation(vec![field_error(name, "TOO_MANY")]));
    }
    let ids: Vec<Uuid> = conditions
        .iter()
        .map(|condition| condition.field_id)
        .collect();
    let found: HashMap<Uuid, CustomField> = definitions(tx, Some(ids.as_slice()), false)
        .await?
        .into_iter()
        .map(|field| (field.id, field))
        .collect();
    let mut check = Check::default();
    let mut checked = Vec::with_capacity(conditions.len());
    for (index, condition) in conditions.iter().enumerate() {
        let at = |member: &str| format!("{name}[{index}].{member}");
        let Some(field) = found.get(&condition.field_id) else {
            check.fail(&at("field_id"), "NOT_FOUND");
            continue;
        };
        if !rights.may_read(field.category) {
            return Err(forbidden());
        }
        if !field.field_type.accepts(condition.test) {
            check.fail(&at("test"), "NOT_FOR_TYPE");
            continue;
        }
        let mut row = Checked {
            field_id: field.id,
            test: condition.test.code(),
            pattern: None,
            number_from: None,
            number_to: None,
            date_from: None,
            date_to: None,
            option_ids: Vec::new(),
            yes: None,
        };
        match condition.test {
            CustomFieldTest::Contains => {
                let text = check.text(
                    &at("text"),
                    condition.text.as_deref().unwrap_or_default(),
                    100,
                );
                row.pattern = Some(like_pattern(&text));
            }
            CustomFieldTest::Between if field.field_type == CustomFieldType::Number => {
                let read = |end: &Option<String>| end.as_deref().map(parse_number);
                let (from, to) = (read(&condition.number_from), read(&condition.number_to));
                let readable = [from, to].iter().flatten().all(Option::is_some);
                let (from, to) = (from.flatten(), to.flatten());
                if (from.is_none() && to.is_none()) || !readable {
                    check.fail(&at("number_from"), "INVALID_VALUE");
                } else if let (Some(from), Some(to)) = (from, to)
                    && from > to
                {
                    check.fail(&at("number_from"), "AFTER_TO");
                }
                (row.number_from, row.number_to) = (from, to);
            }
            CustomFieldTest::Between => {
                let (from, to) = (condition.date_from, condition.date_to);
                if from.is_none() && to.is_none() {
                    check.fail(&at("date_from"), "INVALID_VALUE");
                } else if let (Some(from), Some(to)) = (from, to)
                    && from > to
                {
                    check.fail(&at("date_from"), "AFTER_TO");
                }
                row.date_from = from.map(|day| day.to_string());
                row.date_to = to.map(|day| day.to_string());
            }
            CustomFieldTest::AnyOf => {
                let chosen = condition.option_ids.clone().unwrap_or_default();
                let known = chosen
                    .iter()
                    .all(|id| field.options.iter().any(|option| &option.id == id));
                if chosen.is_empty() || chosen.len() > OPTIONS_MAX || !known {
                    check.fail(&at("option_ids"), "INVALID_VALUE");
                }
                row.option_ids = chosen;
            }
            CustomFieldTest::Is => match condition.yes {
                Some(yes) => row.yes = Some(yes),
                None => check.fail(&at("yes"), "INVALID_VALUE"),
            },
            CustomFieldTest::Set | CustomFieldTest::NotSet => {}
        }
        checked.push(row);
    }
    check.finish()?;
    Ok(checked)
}

/// THE query of custom-field conditions. An employee is left out when some condition fails: NOT_SET
/// fails on any value, every other test fails when no value of the field passes it.
async fn matching_ids(tx: &mut TenantTx, checked: &[Checked]) -> Result<Vec<Uuid>, AppError> {
    let ids: Vec<Uuid> = sqlx::query_scalar(
        "SELECT e.id FROM employees e \
         WHERE e.tenant_id = $1 AND NOT EXISTS ( \
           SELECT 1 FROM jsonb_to_recordset($2::jsonb) AS f (field_id uuid, test text, pattern text, \
               number_from numeric, number_to numeric, date_from text, date_to text, option_ids text[], yes boolean) \
           WHERE (f.test = 'NOT_SET') = EXISTS ( \
             SELECT 1 FROM employee_field_values v \
             WHERE v.tenant_id = e.tenant_id AND v.employee_id = e.id AND v.field_id = f.field_id \
               AND CASE f.test \
                 WHEN 'CONTAINS' THEN (v.value #>> '{}') ILIKE f.pattern \
                 WHEN 'BETWEEN' THEN CASE WHEN jsonb_typeof(v.value) = 'number' \
                   THEN (f.number_from IS NULL OR (v.value #>> '{}')::numeric >= f.number_from) \
                    AND (f.number_to IS NULL OR (v.value #>> '{}')::numeric <= f.number_to) \
                   ELSE (f.date_from IS NULL OR (v.value #>> '{}') COLLATE \"C\" >= f.date_from) \
                    AND (f.date_to IS NULL OR (v.value #>> '{}') COLLATE \"C\" <= f.date_to) END \
                 WHEN 'ANY_OF' THEN v.value ?| f.option_ids \
                 WHEN 'IS' THEN v.value = to_jsonb(f.yes) \
                 ELSE true END)) \
         ORDER BY e.id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(json!(checked))
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("match custom field values"))?;
    Ok(ids)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn choices() -> Vec<CustomFieldOption> {
        ["a", "b", "c"]
            .iter()
            .map(|id| CustomFieldOption {
                id: (*id).to_owned(),
                label_ar: format!("ع{id}"),
                label_en: id.to_uppercase(),
            })
            .collect()
    }

    fn stored(field_type: CustomFieldType, data: CustomFieldValue) -> Result<Value, AppError> {
        let mut check = Check::default();
        let value = field_type.store(&data, &choices(), &mut check, "value");
        check.finish()?;
        Ok(value.expect("a value when the check passed"))
    }

    #[test]
    fn each_type_stores_its_own_member_and_reads_it_back() {
        let cases = [
            (
                CustomFieldType::Text,
                CustomFieldValue {
                    text: Some(" x ".into()),
                    ..Default::default()
                },
                json!("x"),
            ),
            (
                CustomFieldType::Number,
                CustomFieldValue {
                    number: Some("2.5".into()),
                    ..Default::default()
                },
                json!(2.5),
            ),
            (
                CustomFieldType::Date,
                CustomFieldValue {
                    date: CivilDate::from_ymd(2026, 12, 20),
                    ..Default::default()
                },
                json!("2026-12-20"),
            ),
            (
                CustomFieldType::SingleChoice,
                CustomFieldValue {
                    option_ids: Some(vec!["b".into()]),
                    ..Default::default()
                },
                json!("b"),
            ),
            (
                CustomFieldType::MultiChoice,
                CustomFieldValue {
                    option_ids: Some(vec!["c".into(), "a".into()]),
                    ..Default::default()
                },
                json!(["a", "c"]),
            ),
            (
                CustomFieldType::YesNo,
                CustomFieldValue {
                    yes: Some(false),
                    ..Default::default()
                },
                json!(false),
            ),
        ];
        for (field_type, data, expected) in cases {
            let value = stored(field_type, data).expect("valid");
            assert_eq!(value, expected, "{field_type:?}");
            assert!(
                field_type.load(&value).is_some(),
                "{field_type:?} reads back"
            );
        }
    }

    #[test]
    fn a_value_of_another_type_or_an_unknown_choice_is_refused() {
        let text_in_number = CustomFieldValue {
            text: Some("1".into()),
            ..Default::default()
        };
        assert!(stored(CustomFieldType::Number, text_in_number).is_err());
        let two_members = CustomFieldValue {
            text: Some("x".into()),
            yes: Some(true),
            ..Default::default()
        };
        assert!(stored(CustomFieldType::Text, two_members).is_err());
        let unknown = CustomFieldValue {
            option_ids: Some(vec!["z".into()]),
            ..Default::default()
        };
        assert!(stored(CustomFieldType::SingleChoice, unknown).is_err());
        let two_for_single = CustomFieldValue {
            option_ids: Some(vec!["a".into(), "b".into()]),
            ..Default::default()
        };
        assert!(stored(CustomFieldType::SingleChoice, two_for_single).is_err());
        let repeated = CustomFieldValue {
            option_ids: Some(vec!["a".into(), "a".into()]),
            ..Default::default()
        };
        assert!(stored(CustomFieldType::MultiChoice, repeated).is_err());
        let huge = CustomFieldValue {
            number: Some("1234567890123".into()),
            ..Default::default()
        };
        assert!(stored(CustomFieldType::Number, huge).is_err());
        let empty_text = CustomFieldValue {
            text: Some("  ".into()),
            ..Default::default()
        };
        assert!(stored(CustomFieldType::Text, empty_text).is_err());
    }

    #[test]
    fn each_test_fits_only_its_types() {
        assert!(CustomFieldType::Text.accepts(CustomFieldTest::Contains));
        assert!(!CustomFieldType::Number.accepts(CustomFieldTest::Contains));
        assert!(CustomFieldType::Date.accepts(CustomFieldTest::Between));
        assert!(!CustomFieldType::YesNo.accepts(CustomFieldTest::Between));
        assert!(CustomFieldType::MultiChoice.accepts(CustomFieldTest::AnyOf));
        assert!(!CustomFieldType::Text.accepts(CustomFieldTest::AnyOf));
        assert!(CustomFieldType::YesNo.accepts(CustomFieldTest::Is));
        assert!(CustomFieldType::Number.accepts(CustomFieldTest::NotSet));
    }

    #[test]
    fn the_category_names_its_rights() {
        assert_eq!(
            CustomFieldCategory::Personal.read_permission(),
            PERSONAL_READ
        );
        assert_eq!(
            CustomFieldCategory::Personal.write_permission(),
            PERSONAL_WRITE
        );
        assert_eq!(CustomFieldCategory::Job.read_permission(), EMPLOYEE_READ);
        assert_eq!(CustomFieldCategory::Job.write_permission(), EMPLOYEE_WRITE);
    }

    #[test]
    fn list_parameters_are_parsed_or_refused() {
        let id = Uuid::now_v7();
        let filters = format!(r#"[{{"field_id":"{id}","test":"IS","yes":true}}]"#);
        let query = ListQuery::parse(Some(&filters), Some(&format!("{id}"))).expect("parsed");
        assert_eq!(query.conditions.len(), 1);
        assert_eq!(query.columns, vec![id]);
        assert!(ListQuery::parse(Some("{"), None).is_err());
        assert!(ListQuery::parse(None, Some("not-an-id")).is_err());
        assert!(
            ListQuery::parse(Some(" "), Some(""))
                .expect("empty")
                .is_empty()
        );
    }
}
