//! What a printed or exported sheet contains (T-0149 part 2b, spec ux/15 §12). The `reports` crate
//! makes the PDF and the workbook from it, after this transaction is closed, and then calls
//! [`record_export`]: without the audit event no file leaves.

use access::Caller;
use audit::{Action, RequestMeta};
use kernel::AppError;
use serde_json::json;
use uuid::Uuid;

use super::read::{employee_wire, header, item_wire, lines_of, searched};
use super::write::record;
use super::{
    PeopleFilter, SheetDifference, SheetEmployee, SheetItem, SheetItemState, SheetOf, TimeSheet,
    covers, differences, mask_of, month_of, names_of, open_for_write, people_of, records_of,
};
use crate::{Attendance, SHEET_MANAGE, invalid};

pub const SHEET_EXPORTED: Action = Action::new("time.sheet.export");

/// The sheet with everything its files show, for the people in reach that match the filter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SheetExport {
    pub entity_name_ar: String,
    /// The org unit filter, by name.
    pub org_unit_name_ar: Option<String>,
    /// The name filter.
    pub q: Option<String>,
    pub sheet: TimeSheet,
    pub people: Vec<SheetEmployee>,
    /// The decided rows, by person and day.
    pub decisions: Vec<SheetItem>,
    pub differences: Vec<SheetDifference>,
}

/// Reads the sheet for a file (`time.sheet.manage`). 400 `org_unit_id` TOO_MANY_ROWS for more than
/// `most` people.
pub async fn export_data(
    module: &Attendance,
    caller: &Caller<'_>,
    of: impl Into<SheetOf>,
    month: &str,
    filter: &PeopleFilter,
    most: usize,
) -> Result<SheetExport, AppError> {
    let of = of.into();
    let range = month_of(month)?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let (grants, scope) = open_for_write(module, &mut tx, caller, SHEET_MANAGE, of, range).await?;
    let entity_name_ar = tenancy::legal_entities::names(&mut tx)
        .await?
        .into_iter()
        .find(|(id, _, _)| *id == of.entity)
        .map(|(_, name, _)| name)
        .ok_or_else(AppError::not_found)?;
    let org_unit_name_ar = match filter.org_unit_id {
        None => None,
        Some(unit) => {
            let (name, _) = people::reporting::org_unit_name(&mut tx, unit)
                .await?
                .ok_or_else(|| invalid("org_unit_id", "INVALID_VALUE"))?;
            Some(name)
        }
    };
    let only = searched(&mut tx, filter.q.as_deref()).await?;
    let wanted = |unit: &[Uuid]| filter.org_unit_id.is_none_or(|id| unit.contains(&id));
    let mut people = people_of(&mut tx, caller, &scope, only.as_ref()).await?;
    people.retain(|p| covers(&grants, caller, p) && wanted(&p.subject.org_units));
    if people.len() > most {
        return Err(invalid("org_unit_id", "TOO_MANY_ROWS"));
    }
    let records = records_of(module, &mut tx, &scope, &people).await?;
    let sheet = header(module, &mut tx, caller, &scope, &grants, &people, &records).await?;
    let mut differences = differences::of_sheet(module, &mut tx, caller, &grants, &scope).await?;
    differences.retain(|(_, p)| {
        only.as_ref().is_none_or(|ids| ids.contains(&p.facts.id)) && wanted(&p.subject.org_units)
    });

    let mut users: Vec<Uuid> = records.exclusions.values().map(|e| e.by).collect();
    users.extend(records.decisions.values().map(|d| d.by));
    let names = names_of(&mut tx, &users).await?;
    let mask = mask_of(module, &mut tx, caller, &records).await?;
    tx.commit().await?;
    let decisions = people
        .iter()
        .flat_map(|person| lines_of(person, &records))
        .filter(|line| line.state == SheetItemState::Decided)
        .map(|line| item_wire(&line, &scope, &records, &names, &mask))
        .collect();
    Ok(SheetExport {
        entity_name_ar,
        org_unit_name_ar,
        q: filter
            .q
            .as_deref()
            .map(str::trim)
            .filter(|q| !q.is_empty())
            .map(str::to_owned),
        people: people
            .iter()
            .map(|person| employee_wire(person, &scope, &records, &names))
            .collect(),
        decisions,
        differences: differences
            .into_iter()
            .map(|(difference, _)| difference)
            .collect(),
        sheet,
    })
}

/// The audit event of a file: who, which sheet, which format, how many people. The searched name
/// is not written.
pub async fn record_export(
    module: &Attendance,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    export: &SheetExport,
    filter: &PeopleFilter,
    format: &'static str,
) -> Result<(), AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    record(
        &mut tx,
        caller,
        meta,
        SHEET_EXPORTED,
        ("legal_entity", export.sheet.legal_entity_id),
        (
            None,
            Some(json!({
                "month": export.sheet.month, "format": format, "status": export.sheet.status,
                "version_no": export.sheet.version_no, "org_unit_id": filter.org_unit_id,
                "searched": export.q.is_some(), "employee_count": export.people.len(),
            })),
        ),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}
