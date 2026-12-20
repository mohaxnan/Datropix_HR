//! The employee list as an Excel workbook (T-0210): exactly the people the list's filters find, with
//! the columns the reader chose, in his order. It has the right and the reach of the list itself
//! (`people.employee.read` at any scope: a reader of some employees gets only those, T-0239) and the
//! list's own query (`people::employees::matching`), so the file never holds anybody or anything
//! the screen does not.
//!
//! The columns are the list's one registry (`people::employee_list::EmployeeColumn`): personal
//! columns need `people.personal.read`, identity numbers and the reason of leaving need
//! `people.employee.read` for the whole company (403 otherwise); no IBAN or pay can be asked for.
//! After them come the company's own fields asked for with `custom_columns` (T-0238), with the rights
//! of the list: a PERSONAL field needs `people.personal.read`.

use std::collections::BTreeMap;

use audit::{Actor, AuditEvent, RequestMeta};
use kernel::{AppError, CivilDate};
use people::custom_fields::{self, CustomField};
use people::employee_list::{ColumnValue, state_word, status_word};
use people::employees::{EmployeeFilter, EmployeeSummary, ListReader, ListStart};
use serde_json::{Map, Value, json};
use uuid::Uuid;

pub use people::employee_list::EmployeeColumn;

use crate::xlsx::{Cell, Sheet, column, named_column, render_book};
use crate::{ENTITY_LABEL, REPORT_EXPORTED, ReportFile, Reports, invalid};

/// The most people in one file; more are refused, never cut off silently.
pub const MAX_ROWS: i64 = 10_000;

/// The columns of the list when nobody chose any.
const DEFAULT: &[EmployeeColumn] = &[
    EmployeeColumn::EmployeeCode,
    EmployeeColumn::NameAr,
    EmployeeColumn::LegalEntity,
    EmployeeColumn::OrgUnit,
    EmployeeColumn::Position,
    EmployeeColumn::HireDate,
    EmployeeColumn::Status,
];

/// The comma-separated codes of `columns`, in that order; the default columns when nothing is given.
/// 400 for an unknown or repeated one.
pub fn parse_columns(columns: Option<&str>) -> Result<Vec<EmployeeColumn>, AppError> {
    let chosen = people::employee_list::parse_columns("columns", columns)?;
    Ok(if chosen.is_empty() {
        DEFAULT.to_vec()
    } else {
        chosen
    })
}

/// Needs `people.employee.read` at any scope (a reader of some employees gets only those); each
/// column beyond the list needs its right (403). 400 `TOO_MANY_ROWS` above [`MAX_ROWS`] people.
/// Audited like every export; the search text is not written down, it may be a name or a number.
pub async fn export(
    reports: &Reports,
    ctx: &people::Ctx<'_>,
    meta: &RequestMeta,
    filter: &EmployeeFilter,
    columns: &[EmployeeColumn],
) -> Result<ReportFile, AppError> {
    let mut tx = ctx
        .database
        .begin_tenant(&ctx.caller.principal.tenant)
        .await?;
    let reader = ListReader::of(ctx.caller, &mut tx).await?;
    // The file fills exactly its own columns (the list's `columns` parameter is not used here).
    let filter = EmployeeFilter {
        columns: columns.to_vec(),
        ..filter.clone()
    };
    let filter = &filter;
    let people = people::employees::matching(
        &mut tx,
        ctx.keyring,
        filter,
        &reader,
        &ListStart::First,
        MAX_ROWS + 1,
    )
    .await?;
    if i64::try_from(people.len()).unwrap_or(i64::MAX) > MAX_ROWS {
        return Err(invalid("columns", "TOO_MANY_ROWS"));
    }
    let entities: BTreeMap<Uuid, String> = tenancy::legal_entities::names(&mut tx)
        .await?
        .into_iter()
        .map(|(id, name_ar, _)| (id, name_ar))
        .collect();
    let unit = match filter.org_unit_id {
        Some(id) => people::reporting::org_unit_name(&mut tx, id).await?,
        None => None,
    };
    // Checked by `matching` (known, active, readable): read here for their labels, in the order asked.
    let found =
        custom_fields::definitions(&mut tx, Some(filter.custom.columns.as_slice()), false).await?;
    let custom: Vec<CustomField> = filter
        .custom
        .columns
        .iter()
        .filter_map(|id| found.iter().find(|field| field.id == *id).cloned())
        .collect();
    let today = reports.today();
    let sheet = Sheet {
        name: "الموظفون",
        columns: columns
            .iter()
            .map(|chosen| column(chosen.header_ar(), chosen.width()))
            .chain(
                custom
                    .iter()
                    .map(|field| named_column(field.label_ar.clone(), 20.0)),
            )
            .collect(),
        rows: people
            .iter()
            .map(|person| {
                columns
                    .iter()
                    .map(|column| cell(*column, person, &entities))
                    .chain(custom.iter().map(|field| custom_cell(field, person)))
                    .collect()
            })
            .collect(),
    };
    let info = Sheet {
        name: "معلومات الملف",
        columns: vec![column("البند", 28.0), column("القيمة", 60.0)],
        rows: about(
            filter,
            &people,
            &entities,
            unit.as_ref().map(|(name_ar, _)| name_ar.as_str()),
            today,
        ),
    };
    let bytes = render_book(&info, &[], &[sheet])?;
    let codes: Vec<&str> = columns.iter().map(|column| column.code()).collect();
    audit::record(
        &mut tx,
        &Actor::from_principal(&ctx.caller.principal),
        meta,
        AuditEvent {
            action: REPORT_EXPORTED,
            entity_type: "report",
            entity_id: None,
            before: None,
            after: Some(json!({
                "report": "EMPLOYEE_LIST",
                "format": "XLSX",
                "filters": audited(filter),
                "columns": codes,
                "row_count": people.len(),
            })),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(ReportFile {
        file_name: format!("employees-{today}.xlsx"),
        bytes,
        row_count: people.len(),
    })
}

fn cell(
    column: EmployeeColumn,
    person: &EmployeeSummary,
    entities: &BTreeMap<Uuid, String>,
) -> Cell {
    match column.value(person) {
        ColumnValue::Empty => Cell::opt_text(None),
        ColumnValue::Text(text) => Cell::text(&text),
        ColumnValue::Date(day) => Cell::Date(day),
        ColumnValue::LegalEntity(id) => Cell::opt_text(entities.get(&id).map(String::as_str)),
    }
}

fn custom_cell(field: &CustomField, person: &EmployeeSummary) -> Cell {
    let value = person
        .custom_values
        .iter()
        .find(|value| value.field_id == field.id)
        .and_then(|value| value.value.as_ref());
    Cell::opt_text(custom_fields::display_ar(field, value).as_deref())
}

/// The information sheet: how many people, on which day, and which filters were set. A filter that
/// names a record shows its name, read from the people found; with nobody found it stays empty.
fn about(
    filter: &EmployeeFilter,
    people: &[EmployeeSummary],
    entities: &BTreeMap<Uuid, String>,
    unit: Option<&str>,
    today: chrono::NaiveDate,
) -> Vec<Vec<Cell>> {
    let mut rows = vec![
        vec![Cell::text("الملف"), Cell::text("قائمة الموظفين")],
        vec![Cell::text("تاريخ الإعداد"), Cell::Date(today)],
        vec![
            Cell::text("عدد الموظفين"),
            Cell::Int(crate::count(people.len())),
        ],
    ];
    let first = people.first();
    let mut row = |label: &str, value: Cell| rows.push(vec![Cell::text(label), value]);
    if filter.q.as_deref().is_some_and(|q| !q.trim().is_empty()) {
        row("بحث بنص", Cell::text("نعم"));
    }
    if let Some(status) = filter.status {
        row("الحالة", Cell::text(status_word(status)));
    }
    if let Some(id) = filter.legal_entity_id {
        row(
            ENTITY_LABEL,
            Cell::opt_text(entities.get(&id).map(String::as_str)),
        );
    }
    if filter.org_unit_id.is_some() {
        row("الإدارة والإدارات التابعة لها", Cell::opt_text(unit));
    }
    if filter.position_id.is_some() {
        let name = first.and_then(|person| person.position_title_ar.as_deref());
        row("المسمى الوظيفي", Cell::opt_text(name));
    }
    if filter.manager_id.is_some() {
        let name = first.and_then(|person| person.manager_name_ar.as_deref());
        row("المدير المباشر", Cell::opt_text(name));
    }
    if filter.work_location_id.is_some() {
        let name = first.and_then(|person| person.work_location_name_ar.as_deref());
        row("مكان العمل", Cell::opt_text(name));
    }
    if let Some(nationality) = &filter.nationality {
        row("الجنسية", Cell::text(nationality));
    }
    if let Some(from) = filter.contract_end_from {
        row("نهاية العقد من", Cell::Date(from.as_naive()));
    }
    if let Some(to) = filter.contract_end_to {
        row("نهاية العقد إلى", Cell::Date(to.as_naive()));
    }
    // T-0239.
    if let Some(state) = filter.employment_state {
        row("الوضع الوظيفي", Cell::text(state_word(state)));
    }
    if filter.document_expiry.is_some() {
        row("وثائق منتهية أو قريبة الانتهاء", Cell::text("نعم"));
    }
    if let Some(from) = filter.hire_date_from {
        row("المباشرة من", Cell::Date(from.as_naive()));
    }
    if let Some(to) = filter.hire_date_to {
        row("المباشرة إلى", Cell::Date(to.as_naive()));
    }
    if filter.group_id.is_some() {
        row("مجموعة موظفين", Cell::text("نعم"));
    }
    rows
}

/// The filters as the audit event keeps them: ids, codes and dates; of a search only that there was one.
fn audited(filter: &EmployeeFilter) -> Value {
    let id = |id: Option<Uuid>| id.map(|id| json!(id));
    let day = |day: Option<CivilDate>| day.map(|day| json!(day));
    let searched = filter.q.as_deref().is_some_and(|q| !q.trim().is_empty());
    [
        ("searched", searched.then_some(Value::Bool(true))),
        ("status", filter.status.map(|status| json!(status))),
        ("legal_entity_id", id(filter.legal_entity_id)),
        ("org_unit_id", id(filter.org_unit_id)),
        ("position_id", id(filter.position_id)),
        ("manager_id", id(filter.manager_id)),
        ("work_location_id", id(filter.work_location_id)),
        ("nationality", filter.nationality.as_ref().map(|n| json!(n))),
        ("contract_end_from", day(filter.contract_end_from)),
        ("contract_end_to", day(filter.contract_end_to)),
        // T-0239: codes, ids and dates only.
        (
            "employment_state",
            filter.employment_state.map(|state| json!(state)),
        ),
        (
            "document_expiry",
            filter.document_expiry.map(|expiry| json!(expiry)),
        ),
        (
            "expiry_document",
            filter.expiry_document.map(|document| json!(document)),
        ),
        (
            "expiry_within_days",
            filter.expiry_within_days.map(|days| json!(days)),
        ),
        (
            "payment_details",
            filter.payment_details.map(|details| json!(details)),
        ),
        (
            "contract_type",
            filter.contract_type.map(|kind| json!(kind)),
        ),
        ("hire_date_from", day(filter.hire_date_from)),
        ("hire_date_to", day(filter.hire_date_to)),
        ("group_id", id(filter.group_id)),
        (
            "user_account",
            filter.user_account.map(|account| json!(account)),
        ),
        // Which fields were filtered by and shown, never the values asked for (T-0238).
        (
            "custom_filter_field_ids",
            (!filter.custom.conditions.is_empty()).then(|| {
                json!(
                    filter
                        .custom
                        .conditions
                        .iter()
                        .map(|condition| condition.field_id)
                        .collect::<Vec<_>>()
                )
            }),
        ),
        (
            "custom_column_field_ids",
            (!filter.custom.columns.is_empty()).then(|| json!(filter.custom.columns)),
        ),
    ]
    .into_iter()
    .filter_map(|(key, value)| value.map(|value| (key.to_owned(), value)))
    .collect::<Map<String, Value>>()
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_keep_the_order_they_were_chosen_in() {
        let chosen = parse_columns(Some("CONTRACT_END, NAME_AR")).unwrap();
        assert_eq!(
            chosen,
            [EmployeeColumn::ContractEnd, EmployeeColumn::NameAr]
        );
        assert_eq!(parse_columns(None).unwrap(), DEFAULT);
        assert_eq!(parse_columns(Some(" ")).unwrap(), DEFAULT);
    }

    #[test]
    fn a_column_outside_the_list_is_refused() {
        for (columns, code) in [
            ("NAME_AR,IBAN", "INVALID_VALUE"),
            ("BASIC_SALARY", "INVALID_VALUE"),
            ("NAME_AR,", "INVALID_VALUE"),
            ("NAME_AR,NAME_AR", "DUPLICATE"),
        ] {
            let error = parse_columns(Some(columns)).unwrap_err();
            assert_eq!(error.details[0].code, code, "{columns}");
        }
    }

    #[test]
    fn the_search_text_is_not_audited() {
        let filter = EmployeeFilter {
            q: Some("1000000001".into()),
            nationality: Some("EGY".into()),
            ..EmployeeFilter::default()
        };
        assert_eq!(
            audited(&filter),
            json!({"searched": true, "nationality": "EGY"})
        );
    }
}
