//! The salary table of a run as an Excel workbook (card T-0201) or a PDF (T-0280 S5): the people and the columns on the
//! screen, in their order, with the total of those people.
//!
//! The browser names people and columns, nothing else. Everything written comes from the database: the
//! stored payslips (nothing is calculated again), names, department and the like as recorded today. A
//! person who is not in the run or a column the run does not have refuses the whole file, and so does a
//! table that was read before another calculation (`calculated_at`): the file never differs from the
//! screen without saying so.
//!
//! Money stays integer halalas until the cell and is written as a number; every text goes through
//! `write_string`, so a name that starts with `=` stays a name. The PDF shows the same cells, as many columns beside the
//! employee as fit on a page ([`crate::print_table`]).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::NaiveDate;
use kernel::{AppError, EmployeeRef, Timestamp};
use people::payroll::PayrollRowFacts;
use rust_xlsxwriter::{Format, FormatAlign, Workbook, Worksheet, XlsxError};
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::calc::{
    LineKind, PayLine, is_joiner_difference, is_paid_leave, is_part_of_component, is_salary_change,
    is_salary_cut,
};
use crate::columns::{Groups, OutsideSum, RunColumnGroup, RunColumnPart, part_name};
use crate::group_rights::{GroupRight, on_run};
use crate::loan_columns::{is_of_loans, paid_out_name, rest_name};
use crate::payslip_pdf::{PayslipLanguage, PayslipPdf, change_name, month_name};
use crate::payslips::{Payslip, column_names, payslips_of, previous_run_id, words_of};
use crate::print_table::{Column, Printed, figure};
use crate::reporting::printed_names;
use crate::runs::{PayrollRun, RunStatus, load};
use crate::{Payroll, conflict, field_error, invalid};

/// The salary table of a run was downloaded: how many people and whose, which columns; no amounts.
pub const TABLE_DOWNLOADED: Action = Action::new("payroll.run.download_table");
/// Most people in one file.
pub const MAX_PEOPLE: usize = 2_000;
/// Most columns beside the employee.
pub const MAX_COLUMNS: usize = 200;
/// Most cells of one PDF, with the employee repeated beside each part of the columns: the workbook takes more.
const MAX_PRINTED_CELLS: usize = 40_000;
/// Most employees one audit row names: an audit value takes 65,536 bytes (migration 0010), and the columns are in the first one.
const AUDITED_PEOPLE: usize = 500;

/// A column of the salary table. The employee (number and name) always comes first and is not named.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RunTableColumnName {
    Department,
    JobTitle,
    Nationality,
    PaymentMethod,
    /// Days paid.
    WorkDays,
    /// The line BASIC with the lines that carry a part of it (`is_part_of_component`: JOINER_DIFFERENCE_BASIC,
    /// PAID_LEAVE_BASIC, SALARY_CHANGE_BASIC). One of those that is asked for as an ITEM too is still
    /// counted here, as an allowance is in ALLOWANCES. So is a line with `column_part` BASIC (T-0278).
    Basic,
    /// Every earning that is neither in BASIC nor overtime, with the lines that carry a part of an allowance
    /// (JOINER_DIFFERENCE_ALLOWANCE, PAID_LEAVE_ALLOWANCE, SALARY_CHANGE_ALLOWANCE) under the rule of BASIC.
    Allowances,
    Overtime,
    /// Every deduction but the GOSI share.
    Deductions,
    /// The employee's GOSI share.
    Gosi,
    Net,
    /// Net of this month less the net of the previous month.
    Difference,
    /// One item of the run: `code` and `kind`, as in `RunColumn`.
    Item,
    /// The earnings of group FIXED_PAY (T-0235): the total salary.
    FixedPayTotal,
    /// The earnings of group ADDITION (T-0235): the total additions.
    AdditionsTotal,
    /// Every earning: the payslip's gross (T-0235).
    Gross,
    /// Every deduction: the payslip's deduction amount (T-0235).
    DeductionsTotal,
    /// The additions paid by hand outside the run (T-0280): in no other column. A note above the table names their sum when the
    /// people of the file have some, also without this column.
    OutsideRun,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct RunTableColumn {
    pub column: RunTableColumnName,
    /// Only with ITEM: the line code.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// Only with ITEM: EARNING or DEDUCTION.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<LineKind>,
    /// Only with an ITEM that has `loan_types` in `RunColumn`: the part of this loan type, under its name. Without it and without
    /// `loan_type_rest` the whole item.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub loan_type_id: Option<Uuid>,
    /// As `loan_type_id`, for the part without a loan type. Default false; never both.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub loan_type_rest: bool,
    /// Only with an ITEM: the `part` of the `RunColumn`. Without it the column without a part, never the whole code, so that no
    /// amount is in two columns (T-0278).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<RunColumnPart>,
}

impl RunTableColumn {
    /// The part of a loan item that is asked for: of a type, or `Some(None)` the one without a type.
    fn loan_part(&self) -> Option<Option<Uuid>> {
        match self.loan_type_id {
            None => self.loan_type_rest.then_some(None),
            id => Some(id),
        }
    }

    /// A loan paid out, not one taken back.
    fn is_payout(&self) -> bool {
        self.code.as_deref() == Some(loans::run_payout::LINE_CODE)
    }

    /// Its name when it is of the loan type `name`. A payout says that it is one, whichever columns stand beside it: the type alone
    /// names its instalments (q1145-4).
    fn name_of_type(&self, name: &str, ar: bool) -> String {
        if self.is_payout() {
            paid_out_name(name, ar)
        } else {
            name.to_owned()
        }
    }

    /// Where its name is kept: an item by its code, a loan type by its id and whether it is paid out or taken back, the part without
    /// a type beside the item.
    fn name_key(&self) -> String {
        match self.loan_type_id {
            Some(id) if self.is_payout() => format!("{id}:paid"),
            Some(id) => id.to_string(),
            None if self.loan_type_rest => {
                format!("{}:rest", self.code.as_deref().unwrap_or_default())
            }
            None => {
                let code = self.code.as_deref().unwrap_or_default();
                match self.part {
                    Some(RunColumnPart::Basic) => format!("{code}:BASIC"),
                    Some(RunColumnPart::Allowances) => format!("{code}:ALLOWANCES"),
                    None => code.to_owned(),
                }
            }
        }
    }
}

/// The table to download (card T-0201). Nothing is written when anything is refused: 409 `calculated_at` STALE
/// (the run was calculated again since the table was read); 400 `employee_ids` OUT_OF_RANGE, `employee_ids[n]`
/// NOT_IN_RUN / DUPLICATE, `columns` OUT_OF_RANGE, `columns[n]` NOT_IN_RUN (no such item in the run) / NOT_ALLOWED
/// (ITEM without `code` and `kind`, of kind EMPLOYER, or either of them with another column; `loan_type_id` or `loan_type_rest`
/// with anything but an item of a loan, or both; `part` with anything but ITEM) / DUPLICATE. An item with a `part` the run does not
/// have is NOT_IN_RUN, and so is one without it when all its lines have one.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct RunTableInput {
    /// `calculated_at` of the run whose payslips the table shows.
    pub calculated_at: Timestamp,
    /// 1–2,000 employees of the run, in the order of the rows.
    pub employee_ids: Vec<Uuid>,
    /// At most 200, in their order; may be empty.
    pub columns: Vec<RunTableColumn>,
    /// Default AR.
    pub language: Option<PayslipLanguage>,
}

/// The workbook.
#[derive(Debug, Clone)]
pub struct RunTableFile {
    pub file_name: String,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Cell {
    Text(String),
    /// Halalas, shown in riyals with two decimals.
    Money(i64),
    Int(i64),
    Empty,
}

/// Everything the workbook shows, without a database behind it.
#[derive(Debug, Clone)]
struct Table {
    ar: bool,
    /// Above the header: what the file is, whom it covers, what may still change.
    notes: Vec<String>,
    /// The row of the groups above the header: a name and how many columns it spans, from the first.
    bands: Vec<(String, usize)>,
    headers: Vec<(String, f64)>,
    rows: Vec<Vec<Cell>>,
    total: Vec<Cell>,
}

/// What the cells are read from.
struct Source<'a> {
    month: &'a str,
    ar: bool,
    names: &'a HashMap<Uuid, EmployeeRef>,
    facts: &'a HashMap<Uuid, PayrollRowFacts>,
    /// The net of each employee in the previous month's run; `None` = there is no such run, or it was
    /// never calculated (q514-1).
    previous: Option<&'a HashMap<Uuid, i64>>,
    /// The group of each item of the run (T-0235).
    groups: &'a Groups,
}

/// Needs `payroll.run.read` (company-wide) or a role in the run's pay group, as the table itself. 404 unknown run; 409 `status`
/// NOT_CALCULATED; else see [`RunTableInput`]. Audited with the employees' ids, once the file is made.
pub async fn xlsx(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    run_id: Uuid,
    input: &RunTableInput,
) -> Result<RunTableFile, AppError> {
    let (run, table) = prepare(module, caller, run_id, input).await?;
    // The library error text names no cell value.
    let bytes = tokio::task::spawn_blocking(move || build(&table).map_err(|e| e.to_string()))
        .await
        .map_err(|_| AppError::internal())?
        .map_err(|error| {
            tracing::error!(error = %error, "salary table rendering failed");
            AppError::internal()
        })?;
    record(module, caller, meta, run.id, input, "XLSX").await?;
    Ok(RunTableFile {
        file_name: format!("payroll-{}-{}.xlsx", run.month, input.employee_ids.len()),
        bytes,
    })
}

/// The same table as a PDF on A4 landscape (T-0280 S5). Rights, errors and audit as [`xlsx`]; also 400 `columns`
/// TOO_MANY_TO_PRINT when people and columns are more than one file takes (the workbook takes them), and 429 `employee_ids`
/// BUSY while another file of the company is being made.
pub async fn pdf(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    run_id: Uuid,
    input: &RunTableInput,
) -> Result<PayslipPdf, AppError> {
    let (run, table) = prepare(module, caller, run_id, input).await?;
    let printed = printed(table, &run, module.today());
    if printed.cells() > MAX_PRINTED_CELLS {
        return Err(too_many_to_print());
    }
    let place = crate::payslip_pdf::place(caller.principal.tenant.tenant_id.as_uuid())?;
    let bytes = printed.render(place, too_many_to_print).await?;
    record(module, caller, meta, run.id, input, "PDF").await?;
    Ok(PayslipPdf {
        file_name: format!("payroll-{}-{}.pdf", run.month, input.employee_ids.len()),
        bytes,
    })
}

fn too_many_to_print() -> AppError {
    let mut error = invalid("columns", "TOO_MANY_TO_PRINT");
    error.message =
        "The table is too large for one PDF. Take fewer columns or people, or the Excel file."
            .to_owned();
    error
}

/// The run and everything its table shows, for who may see it.
async fn prepare(
    module: &Payroll,
    caller: &Caller<'_>,
    run_id: Uuid,
    input: &RunTableInput,
) -> Result<(PayrollRun, Table), AppError> {
    let language = input.language.unwrap_or_default();
    let ar = language == PayslipLanguage::Ar;
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    on_run(&mut tx, caller, GroupRight::View, run_id).await?;
    if input.employee_ids.is_empty() || input.employee_ids.len() > MAX_PEOPLE {
        return Err(invalid("employee_ids", "OUT_OF_RANGE"));
    }
    if input.columns.len() > MAX_COLUMNS {
        return Err(invalid("columns", "OUT_OF_RANGE"));
    }
    let run = load(&mut tx, run_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    let Some(calculated_at) = run.calculated_at else {
        return Err(conflict(
            "The run has no payslips yet: calculate it first.",
            "status",
            "NOT_CALCULATED",
        ));
    };
    // As written on the wire: milliseconds.
    if calculated_at.to_string() != input.calculated_at.to_string() {
        return Err(conflict(
            "The run was calculated again since the table was read.",
            "calculated_at",
            "STALE",
        ));
    }
    let payslips = payslips_of(&mut tx, run_id, None).await?;
    let shown = chosen(&payslips, &input.employee_ids)?;
    let groups = Groups::read(&mut tx, &payslips).await?;
    check_columns(&payslips, &input.columns, &groups)?;

    let codes: BTreeSet<String> = input
        .columns
        .iter()
        .filter_map(|column| column.code.clone())
        .collect();
    let codes: Vec<String> = codes.into_iter().collect();
    let mut items: BTreeMap<String, String> = printed_names(
        &mut tx,
        &codes,
        &column_names(&payslips),
        words_of(&payslips),
    )
    .await?
    .into_iter()
    .map(|name| (name.code, if ar { name.name_ar } else { name.name_en }))
    .collect();
    for column in &input.columns {
        let Some(id) = column.loan_type_id else {
            continue;
        };
        let (name_ar, name_en) = groups.loan_types.name(id).ok_or_else(AppError::internal)?;
        let name = if ar { name_ar } else { name_en };
        items.insert(column.name_key(), column.name_of_type(name, ar));
    }
    for column in input.columns.iter().filter(|column| column.loan_type_rest) {
        let code = column.code.as_deref().unwrap_or_default();
        let name = items.get(code).map_or(code, String::as_str);
        let name = rest_name(name, ar);
        items.insert(column.name_key(), name);
    }
    for column in input.columns.iter().filter(|column| column.part.is_some()) {
        let code = column.code.as_deref().unwrap_or_default();
        let name = items.get(code).map_or(code, String::as_str);
        let name = part_name(name, column.part, ar);
        items.insert(column.name_key(), name);
    }
    let names = module
        .attendance
        .approvals
        .org
        .names(&mut tx, &input.employee_ids)
        .await?;
    let facts: HashMap<Uuid, PayrollRowFacts> =
        people::payroll::row_facts(&mut tx, &input.employee_ids)
            .await?
            .into_iter()
            .map(|facts| (facts.employee_id, facts))
            .collect();
    let compares = input
        .columns
        .iter()
        .any(|column| column.column == RunTableColumnName::Difference);
    let mut previous: Option<HashMap<Uuid, i64>> = None;
    if compares && let Some(id) = previous_run_id(&mut tx, &run).await? {
        let before = payslips_of(&mut tx, id, None).await?;
        previous = nets_of(&before);
    }
    let entity = tenancy::legal_entities::names(&mut tx)
        .await?
        .into_iter()
        .find(|(id, _, _)| *id == run.legal_entity_id)
        .map(|(_, name_ar, name_en)| if ar { name_ar } else { name_en })
        .ok_or_else(AppError::internal)?;
    // No connection is held while the file is made.
    tx.commit().await?;

    let source = Source {
        month: &run.month,
        ar,
        names: &names,
        facts: &facts,
        previous: previous.as_ref(),
        groups: &groups,
    };
    let table = Table {
        ar,
        notes: {
            let mut notes = notes(&run, &entity, shown.len(), payslips.len(), language);
            notes.extend(joiner_note(&shown, &input.columns, ar));
            notes.extend(leave_note(&shown, &input.columns, ar));
            let cut = payslips
                .iter()
                .flat_map(|slip| &slip.lines)
                .any(is_salary_cut);
            notes.extend(change_note(&shown, &input.columns, cut, ar));
            notes.extend(outside_notes(&shown, ar));
            notes
        },
        bands: bands(&input.columns, &groups, ar),
        headers: headers(&input.columns, &items, ar),
        total: total(&shown, &input.columns, &groups, ar),
        rows: shown
            .iter()
            .map(|slip| row(slip, &input.columns, &source))
            .collect(),
    };
    Ok((run, table))
}

/// Who took which table, with the ids of its people in as many rows as they need.
async fn record(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    run_id: Uuid,
    input: &RunTableInput,
    format: &str,
) -> Result<(), AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    for (index, ids) in input.employee_ids.chunks(AUDITED_PEOPLE).enumerate() {
        let after = if index == 0 {
            json!({
                "format": format, "language": input.language.unwrap_or_default(),
                "employee_count": input.employee_ids.len(), "employee_ids": ids, "columns": input.columns,
            })
        } else {
            json!({ "part": index + 1, "employee_ids": ids })
        };
        audit::record(
            &mut tx,
            &Actor::from_principal(&caller.principal),
            meta,
            AuditEvent {
                action: TABLE_DOWNLOADED,
                entity_type: "payroll_run",
                entity_id: Some(run_id),
                before: None,
                after: Some(after),
            },
        )
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

/// The payslips of the people asked for, in the order asked for.
fn chosen<'a>(payslips: &'a [Payslip], ids: &[Uuid]) -> Result<Vec<&'a Payslip>, AppError> {
    let in_run: HashMap<Uuid, &Payslip> = payslips
        .iter()
        .map(|slip| (slip.employee_id, slip))
        .collect();
    let mut seen: HashSet<Uuid> = HashSet::new();
    let mut found = Vec::with_capacity(ids.len());
    let mut problems = Vec::new();
    for (index, id) in ids.iter().enumerate() {
        match in_run.get(id) {
            None => problems.push(field_error(format!("employee_ids[{index}]"), "NOT_IN_RUN")),
            Some(_) if !seen.insert(*id) => {
                problems.push(field_error(format!("employee_ids[{index}]"), "DUPLICATE"));
            }
            Some(slip) => found.push(*slip),
        }
    }
    if problems.is_empty() {
        Ok(found)
    } else {
        Err(AppError::validation(problems))
    }
}

fn check_columns(
    payslips: &[Payslip],
    columns: &[RunTableColumn],
    groups: &Groups,
) -> Result<(), AppError> {
    let items: HashSet<(LineKind, &str, Option<RunColumnPart>)> = payslips
        .iter()
        .flat_map(|slip| &slip.lines)
        .map(|line| (line.kind, line.code.as_str(), line.column_part))
        .collect();
    let mut seen: HashSet<&RunTableColumn> = HashSet::new();
    let mut problems = Vec::new();
    for (index, column) in columns.iter().enumerate() {
        let is_item = column.column == RunTableColumnName::Item;
        let code = match (is_item, &column.code, column.kind) {
            (false, None, None) if column.part.is_none() => None,
            (true, Some(_), Some(LineKind::Employer)) => Some("NOT_ALLOWED"),
            (true, Some(code), Some(kind))
                if items.contains(&(kind, code.as_str(), column.part)) =>
            {
                None
            }
            (true, Some(_), Some(_)) => Some("NOT_IN_RUN"),
            _ => Some("NOT_ALLOWED"),
        };
        let code = code.or_else(|| {
            let part = column.loan_part()?;
            let of_loans = is_item
                && is_of_loans(
                    column.code.as_deref().unwrap_or_default(),
                    column.kind.unwrap_or(LineKind::Employer),
                );
            if !of_loans || (part.is_some() && column.loan_type_rest) {
                Some("NOT_ALLOWED")
            } else {
                let has = payslips
                    .iter()
                    .any(|slip| amount(slip, column, groups).is_some());
                (!has).then_some("NOT_IN_RUN")
            }
        });
        let code = code.or_else(|| (!seen.insert(column)).then_some("DUPLICATE"));
        if let Some(code) = code {
            problems.push(field_error(format!("columns[{index}]"), code));
        }
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(AppError::validation(problems))
    }
}

/// The line is counted in this column (the same rule as web `payrollModel.payslipColumns`; the totals of the
/// groups as `/columns` counts them). BASIC and ALLOWANCES hold the lines that carry a part of them, also when
/// such a line has a column of its own beside them, as an allowance has.
fn counts_in(line: &PayLine, column: &RunTableColumn, groups: &Groups) -> bool {
    let code = line.code.as_str();
    let earning = line.kind == LineKind::Earning;
    let deduction = line.kind == LineKind::Deduction;
    match column.column {
        RunTableColumnName::Basic => earning && line.is_basic_pay(),
        RunTableColumnName::Overtime => earning && code == "OVERTIME",
        RunTableColumnName::Allowances => earning && !line.is_basic_pay() && code != "OVERTIME",
        RunTableColumnName::Gosi => deduction && code == "GOSI_EMPLOYEE",
        RunTableColumnName::Deductions => deduction && code != "GOSI_EMPLOYEE",
        RunTableColumnName::FixedPayTotal => {
            earning && groups.of_line(line) == RunColumnGroup::FixedPay
        }
        RunTableColumnName::AdditionsTotal => {
            earning && groups.of_line(line) == RunColumnGroup::Addition
        }
        RunTableColumnName::Item => {
            column.kind == Some(line.kind)
                && column.code.as_deref() == Some(code)
                && column.part == line.column_part
        }
        _ => false,
    }
}

/// The amount of a money column; `None`: not a sum of lines, or an item this person does not have.
fn amount(slip: &Payslip, column: &RunTableColumn, groups: &Groups) -> Option<i64> {
    match column.column {
        RunTableColumnName::Net => Some(slip.net_amount.halalas()),
        RunTableColumnName::Gross => Some(slip.gross_amount.halalas()),
        RunTableColumnName::DeductionsTotal => Some(slip.deduction_amount.halalas()),
        RunTableColumnName::OutsideRun => Some(OutsideSum::of(&slip.facts.outside_run).due),
        RunTableColumnName::Basic
        | RunTableColumnName::Allowances
        | RunTableColumnName::Overtime
        | RunTableColumnName::Deductions
        | RunTableColumnName::Gosi
        | RunTableColumnName::FixedPayTotal
        | RunTableColumnName::AdditionsTotal => Some(sum_of(slip, column, groups)),
        RunTableColumnName::Item if column.loan_part().is_some() => groups
            .loan_types
            .of_slip(slip)
            .into_iter()
            .find(|part| {
                column.code.as_ref() == Some(&part.code)
                    && column.loan_part() == Some(part.loan_type_id)
            })
            .map(|part| part.amount.halalas()),
        RunTableColumnName::Item => slip
            .lines
            .iter()
            .any(|line| counts_in(line, column, groups))
            .then(|| sum_of(slip, column, groups)),
        _ => None,
    }
}

fn sum_of(slip: &Payslip, column: &RunTableColumn, groups: &Groups) -> i64 {
    slip.lines
        .iter()
        .filter(|line| counts_in(line, column, groups))
        .map(|line| line.amount)
        .sum()
}

fn row(slip: &Payslip, columns: &[RunTableColumn], source: &Source<'_>) -> Vec<Cell> {
    let word = |ar: &str, en: &str| {
        let text = if source.ar { ar } else { en };
        text.to_owned()
    };
    let pick = |pair: &(String, String)| word(&pair.0, &pair.1);
    let text = |value: Option<String>| value.map_or(Cell::Empty, Cell::Text);
    let facts = source.facts.get(&slip.employee_id);
    let name = source
        .names
        .get(&slip.employee_id)
        .map(|person| word(&person.full_name_ar, &person.full_name_en));
    let mut cells = vec![Cell::Text(slip.employee_code.clone()), text(name)];
    for column in columns {
        cells.push(match column.column {
            RunTableColumnName::Department => {
                text(facts.and_then(|f| f.org_unit.as_ref()).map(pick))
            }
            RunTableColumnName::JobTitle => {
                text(facts.and_then(|f| f.job_title.as_ref()).map(pick))
            }
            RunTableColumnName::Nationality => {
                text(facts.map(|f| people::countries::country_name(&f.nationality, source.ar)))
            }
            RunTableColumnName::PaymentMethod => text(facts.map(|f| {
                use crate::payslips::PaymentDestination as To;
                match To::of(f.salary_destination, f.account_complete) {
                    To::BankAccountKsa => word("تحويل بنكي", "Bank transfer"),
                    To::PayrollCard => word("بطاقة رواتب", "Payroll card"),
                    To::ForeignBankAccount => {
                        word("حساب في بنك خارج المملكة", "Foreign bank account")
                    }
                    To::Cash => word("نقدًا", "Cash"),
                    To::MissingAccount => word("لا حساب بنكي مسجل", "No bank account on file"),
                }
            })),
            RunTableColumnName::WorkDays => Cell::Int(slip.work_days.days_paid),
            RunTableColumnName::Difference => difference(slip, facts, source),
            _ => amount(slip, column, source.groups).map_or(Cell::Empty, Cell::Money),
        });
    }
    cells
}

/// The net of each person; `None` for a run without payslips: it is nothing to compare with, nobody
/// "was not in it".
fn nets_of(before: &[Payslip]) -> Option<HashMap<Uuid, i64>> {
    (!before.is_empty()).then(|| {
        before
            .iter()
            .map(|slip| (slip.employee_id, slip.net_amount.halalas()))
            .collect()
    })
}

/// As on the screen: nothing to compare with → empty; not in the previous run → a word, no number.
fn difference(slip: &Payslip, facts: Option<&PayrollRowFacts>, source: &Source<'_>) -> Cell {
    let Some(previous) = source.previous else {
        return Cell::Empty;
    };
    if let Some(before) = previous.get(&slip.employee_id) {
        return Cell::Money(slip.net_amount.halalas() - before);
    }
    let joined = facts.is_some_and(|f| f.hire_date.format("%Y-%m").to_string() == source.month);
    let (ar, en) = if joined {
        ("جديد هذا الشهر", "New this month")
    } else {
        ("ليس في مسير الشهر السابق", "Not in last month's run")
    };
    let text = if source.ar { ar } else { en };
    Cell::Text(text.to_owned())
}

/// The last row: sums of the rows above it, in halalas, for the columns of money only.
fn total(shown: &[&Payslip], columns: &[RunTableColumn], groups: &Groups, ar: bool) -> Vec<Cell> {
    let label = if ar { "الإجمالي" } else { "Total" };
    let mut cells = vec![Cell::Text(label.to_owned()), Cell::Empty];
    cells.extend(columns.iter().map(|column| {
        match column.column {
            RunTableColumnName::Department
            | RunTableColumnName::JobTitle
            | RunTableColumnName::Nationality
            | RunTableColumnName::PaymentMethod
            | RunTableColumnName::WorkDays
            | RunTableColumnName::Difference => Cell::Empty,
            _ => Cell::Money(
                shown
                    .iter()
                    .filter_map(|slip| amount(slip, column, groups))
                    .sum(),
            ),
        }
    }));
    cells
}

/// The band of a column in the row above the header (T-0235).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Band {
    Employee,
    Group(RunColumnGroup),
    /// ALLOWANCES and GROSS: fixed pay and additions together.
    Earnings,
}

fn band_of(column: &RunTableColumn, groups: &Groups) -> Band {
    use RunTableColumnName as C;
    match column.column {
        C::Department | C::JobTitle | C::Nationality | C::WorkDays => Band::Employee,
        C::Basic | C::FixedPayTotal => Band::Group(RunColumnGroup::FixedPay),
        C::Overtime | C::AdditionsTotal => Band::Group(RunColumnGroup::Addition),
        C::Allowances | C::Gross => Band::Earnings,
        C::Deductions | C::Gosi | C::DeductionsTotal => Band::Group(RunColumnGroup::Deduction),
        C::Net | C::PaymentMethod | C::Difference | C::OutsideRun => {
            Band::Group(RunColumnGroup::Payment)
        }
        C::Item => {
            let kind = column.kind.unwrap_or(LineKind::Earning);
            Band::Group(groups.get(
                column.code.as_deref().unwrap_or_default(),
                kind,
                column.part,
            ))
        }
    }
}

/// The row of the bands: the employee's two columns first, then one cell over each run of columns of one band.
fn bands(columns: &[RunTableColumn], groups: &Groups, ar: bool) -> Vec<(String, usize)> {
    let pick = |ar_text: &str, en_text: &str| {
        let text = if ar { ar_text } else { en_text };
        text.to_owned()
    };
    let name = |band: Band| match band {
        Band::Employee => pick("الموظف", "Employee"),
        Band::Earnings => pick("الاستحقاقات", "Earnings"),
        Band::Group(RunColumnGroup::FixedPay) => pick("الراتب الثابت", "Fixed pay"),
        Band::Group(RunColumnGroup::Addition) => pick("الإضافات", "Additions"),
        Band::Group(RunColumnGroup::Deduction) => pick("الخصومات", "Deductions"),
        Band::Group(RunColumnGroup::Employer) => pick("حصة المنشأة", "Employer's share"),
        Band::Group(RunColumnGroup::Payment) => pick("الصرف", "Payment"),
    };
    let mut runs: Vec<(Band, usize)> = vec![(Band::Employee, 2)];
    for column in columns {
        let band = band_of(column, groups);
        match runs.last_mut() {
            Some((last, span)) if *last == band => *span += 1,
            _ => runs.push((band, 1)),
        }
    }
    runs.into_iter()
        .map(|(band, span)| (name(band), span))
        .collect()
}

/// The heads of the screen (`packages/i18n` payroll `col.*` and `facts.*`), with their widths.
fn headers(
    columns: &[RunTableColumn],
    items: &BTreeMap<String, String>,
    ar: bool,
) -> Vec<(String, f64)> {
    let pick = |ar_text: &str, en_text: &str| {
        let text = if ar { ar_text } else { en_text };
        text.to_owned()
    };
    let mut headers = vec![
        (pick("الرقم الوظيفي", "Employee number"), 16.0),
        (pick("الموظف", "Employee"), 30.0),
    ];
    // The head of a column that is no item.
    let fixed = |name: RunTableColumnName| {
        Some(match name {
            RunTableColumnName::Department => (pick("القسم", "Department"), 24.0),
            RunTableColumnName::JobTitle => (pick("المسمى الوظيفي", "Job title"), 24.0),
            RunTableColumnName::Nationality => (pick("الجنسية", "Nationality"), 18.0),
            RunTableColumnName::PaymentMethod => (pick("طريقة الدفع", "Payment method"), 20.0),
            RunTableColumnName::WorkDays => (pick("الأيام المدفوعة", "Days paid"), 12.0),
            RunTableColumnName::Basic => (pick("الأساسي", "Basic"), 14.0),
            RunTableColumnName::Allowances => {
                (pick("البدلات والإضافات", "Allowances and additions"), 18.0)
            }
            RunTableColumnName::Overtime => (pick("وقت إضافي", "Overtime"), 14.0),
            RunTableColumnName::Deductions => (pick("الخصومات", "Deductions"), 14.0),
            RunTableColumnName::Gosi => (
                pick("التأمينات (حصة الموظف)", "GOSI (employee share)"),
                18.0,
            ),
            RunTableColumnName::Net => (pick("الصافي", "Net"), 14.0),
            RunTableColumnName::FixedPayTotal => {
                (pick("مجموع الراتب الثابت", "Total fixed pay"), 16.0)
            }
            RunTableColumnName::AdditionsTotal => (pick("مجموع الإضافات", "Total additions"), 16.0),
            RunTableColumnName::Gross => (pick("إجمالي الراتب", "Gross pay"), 16.0),
            RunTableColumnName::DeductionsTotal => {
                (pick("مجموع الخصومات", "Total deductions"), 16.0)
            }
            RunTableColumnName::OutsideRun => (
                pick("يُصرف يدويًا خارج المسير", "Paid by hand outside the run"),
                20.0,
            ),
            RunTableColumnName::Difference => (
                pick("الفرق عن الشهر السابق", "Change from last month"),
                20.0,
            ),
            RunTableColumnName::Item => return None,
        })
    };
    fn name_of<'a>(column: &'a RunTableColumn, items: &'a BTreeMap<String, String>) -> &'a str {
        let code = column.code.as_deref().unwrap_or_default();
        items.get(&column.name_key()).map_or(code, String::as_str)
    }
    let names = |deductions: bool| -> HashSet<&str> {
        columns
            .iter()
            .filter(|column| column.column == RunTableColumnName::Item)
            .filter(|column| !is_part_of_component(column.code.as_deref().unwrap_or_default()))
            .filter(|column| (column.kind == Some(LineKind::Deduction)) == deductions)
            .map(|column| name_of(column, items))
            .collect()
    };
    let (added, deducted) = (names(false), names(true));
    let heads: HashSet<String> = columns
        .iter()
        .filter_map(|column| fixed(column.column))
        .chain(headers.iter().cloned())
        .map(|(text, _)| text)
        .collect();
    let mut seen: HashMap<String, usize> = HashMap::new();
    for column in columns {
        let (text, width) = match fixed(column.column) {
            Some(head) => head,
            None => {
                let code = column.code.as_deref().unwrap_or_default();
                let name = name_of(column, items);
                let of = match column.kind {
                    Some(LineKind::Deduction) => pick("من الخصومات:", "Of deductions:"),
                    _ if is_part_of_component(code) && code.ends_with("_BASIC") => {
                        pick("من الأساسي:", "Of basic:")
                    }
                    _ => pick("من البدلات والإضافات:", "Of allowances and additions:"),
                };
                if is_part_of_component(code) {
                    // A part of BASIC or of ALLOWANCES: it always says of which.
                    (format!("{of} {name}"), 24.0)
                } else if (added.contains(name) && deducted.contains(name)) || heads.contains(name)
                {
                    // Only then the name alone does not say what it is: an addition or a deduction, or a column of its own (q1047-6).
                    (format!("{of} {name}"), 20.0)
                } else {
                    (name.to_owned(), 20.0)
                }
            }
        };
        // Two items may carry one name: the second is «name (2)», so that nobody reads them as one.
        let times = seen.entry(text.clone()).or_default();
        *times += 1;
        let text = if *times == 1 {
            text
        } else {
            format!("{text} ({times})")
        };
        headers.push((text, width));
    }
    headers
}

/// An item of a joiner (the basic salary, an allowance) is shown for the full month, and the column with the days before he
/// joined was not asked for: without this line the item would read as what he was paid. BASIC and ALLOWANCES need no
/// note, they hold those days.
fn joiner_note(shown: &[&Payslip], columns: &[RunTableColumn], ar: bool) -> Option<String> {
    let text = if ar {
        "عمود البند المفرد هنا (الراتب الأساسي أو بدل بعينه) لشهر كامل، ولا يظهر في هذا الملف عمود «فرق تناسب الموظف الجديد» لمن باشر خلال الشهر."
    } else {
        "The column of a single item (basic pay or one allowance) is of a full month here; the column “New joiner proration” is not in this file."
    };
    part_is_missing(shown, columns, is_joiner_difference).then(|| text.to_owned())
}

/// The same of the days of annual leave that a run shows on lines of their own (T-0280 S7).
fn leave_note(shown: &[&Payslip], columns: &[RunTableColumn], ar: bool) -> Option<String> {
    let text = if ar {
        "عمود البند المفرد هنا (الراتب الأساسي أو بدل بعينه) بدون أيام الإجازة السنوية المدفوعة، وعمودها («تسوية راتب الإجازة» أو «بدلات تداخل الإجازات») لا يظهر في هذا الملف."
    } else {
        "The column of a single item (basic pay or one allowance) is without the paid days of annual leave here; their column (“Leave salary adjustment” or “Overlapping leave allowances”) is not in this file."
    };
    part_is_missing(shown, columns, is_paid_leave).then(|| text.to_owned())
}

/// The same of the days before a salary change inside the month (T-0280 S7). `cut` = somebody's pay went down in the run: the column
/// has another name then.
fn change_note(
    shown: &[&Payslip],
    columns: &[RunTableColumn],
    cut: bool,
    ar: bool,
) -> Option<String> {
    let language = if ar {
        PayslipLanguage::Ar
    } else {
        PayslipLanguage::En
    };
    let name = change_name(cut, language);
    let text = if ar {
        format!(
            "عمود البند المفرد هنا (الراتب الأساسي أو بدل بعينه) بالراتب بعد تغييره خلال الشهر، ولا يظهر في هذا الملف عمود «{name}» الذي فيه فرق الأيام قبل التغيير."
        )
    } else {
        format!(
            "The column of a single item (basic pay or one allowance) is at the pay after the salary change inside the month here; the column “{name}” with the difference of the days before it is not in this file."
        )
    };
    part_is_missing(shown, columns, is_salary_change).then_some(text)
}

/// Somebody has a line `is_part` of a component whose ITEM is a column here, and that line has none.
fn part_is_missing(
    shown: &[&Payslip],
    columns: &[RunTableColumn],
    is_part: fn(&str) -> bool,
) -> bool {
    let item = |code: &str| {
        columns
            .iter()
            .any(|column| column.code.as_deref() == Some(code))
    };
    shown
        .iter()
        .flat_map(|slip| &slip.lines)
        .any(|line| is_part(&line.code) && item(line.component()) && !item(&line.code))
}

/// What was recorded in the run and is in none of its figures (T-0280): what is to be paid, and apart from it what was recorded too
/// much.
fn outside_notes(shown: &[&Payslip], ar: bool) -> Vec<String> {
    let sums: Vec<OutsideSum> = shown
        .iter()
        .map(|slip| OutsideSum::of(&slip.facts.outside_run))
        .collect();
    let told = |of: fn(&OutsideSum) -> i64| {
        let people = sums.iter().filter(|sum| of(sum) > 0).count();
        let total = documents::format_money(sums.iter().map(of).sum());
        (people > 0).then_some((people, total))
    };
    let due = told(|sum| sum.due).map(|(people, total)| {
        if ar {
            format!(
                "إضافات مسجلة تُصرف يدويًا خارج المسير: {total} ريال، عدد الموظفين {people}. ليست في الصافي ولا في أي مجموع هنا."
            )
        } else {
            format!(
                "Additions on record that are paid by hand outside the run: SAR {total}, employees: {people}. They are not in the net or in any total here."
            )
        }
    });
    let excess = told(|sum| sum.excess).map(|(people, total)| {
        if ar {
            format!(
                "سُجّل يدويًا أكثر من المستحق: {total} ريال، عدد الموظفين {people}. لم يُطرح من أي مبلغ هنا، ولا يُسترد تلقائيًا."
            )
        } else {
            format!(
                "More on record by hand than is due: SAR {total}, employees: {people}. It is taken off no amount here, and nothing takes it back by itself."
            )
        }
    });
    due.into_iter().chain(excess).collect()
}

fn notes(
    run: &PayrollRun,
    entity: &str,
    shown: usize,
    all: usize,
    language: PayslipLanguage,
) -> Vec<String> {
    let ar = language == PayslipLanguage::Ar;
    let pick = |ar_text: String, en_text: String| if ar { ar_text } else { en_text };
    let month = month_name(&run.month, language);
    let mut notes = vec![
        pick(
            format!("رواتب {month} · {entity} · المبالغ بالريال السعودي"),
            format!("Payroll {month} · {entity} · amounts in SAR"),
        ),
        if shown == all {
            pick(
                format!("كل موظفي المسير ({all})"),
                format!("Everyone in the run ({all})"),
            )
        } else {
            pick(
                format!("{shown} من {all} في المسير، والإجمالي لهم فقط"),
                format!("{shown} of {all} in the run; the total is theirs only"),
            )
        },
    ];
    if run.needs_recalculation {
        notes.push(pick(
            "تغيّر شيء بعد الحساب: المبالغ من آخر حساب للمسير.".to_owned(),
            "Something changed after the calculation: the amounts are those of the last one."
                .to_owned(),
        ));
    }
    if run.is_trial {
        notes.push(pick(
            "مسير تجريبي: لا يُرسل للموافقة ولا يُقفل ولا يُصرف.".to_owned(),
            "TRIAL RUN: never sent for approval, locked or paid.".to_owned(),
        ));
    } else if !matches!(run.status, RunStatus::Approved | RunStatus::Locked) {
        notes.push(pick(
            "المسير لم يُعتمد بعد، وقد تتغير المبالغ.".to_owned(),
            "The run is not approved yet, so the amounts may change.".to_owned(),
        ));
    }
    notes
}

// --- the PDF ----------------------------------------------------------------------------------------

/// The table as it is printed: the same notes, bands, columns, rows and total as the workbook.
fn printed(table: Table, run: &PayrollRun, today: NaiveDate) -> Printed {
    let ar = table.ar;
    let pick = |ar_text: &str, en_text: &str| {
        let text = if ar { ar_text } else { en_text };
        text.to_owned()
    };
    let mark = if run.is_trial {
        pick("مسير تجريبي", "TRIAL RUN")
    } else if matches!(run.status, RunStatus::Approved | RunStatus::Locked) {
        String::new()
    } else {
        pick(
            "مسودة: المسير لم يُعتمد بعد",
            "DRAFT: the run is not approved yet",
        )
    };
    let is_figure = |cell: &Cell| matches!(cell, Cell::Money(_) | Cell::Int(_));
    let band_of: Vec<usize> = table
        .bands
        .iter()
        .enumerate()
        .flat_map(|(index, (_, span))| std::iter::repeat_n(index, *span))
        .collect();
    let columns = table
        .headers
        .into_iter()
        .enumerate()
        .map(|(index, (head, width))| Column {
            head,
            band: band_of.get(index).copied().unwrap_or_default(),
            // The widths of the workbook are in characters.
            width: match index {
                0 => 200,
                1 => 420,
                _ => (width * 15.0).clamp(210.0, 360.0) as u32,
            },
            figures: table
                .rows
                .iter()
                .chain([&table.total])
                .any(|row| row.get(index).is_some_and(is_figure)),
        })
        .collect();
    let text = |cells: Vec<Cell>| -> Vec<String> {
        cells
            .into_iter()
            .map(|cell| match cell {
                Cell::Text(text) => text,
                Cell::Money(halalas) => figure(&documents::format_money(halalas)),
                Cell::Int(value) => figure(&value.to_string()),
                Cell::Empty => String::new(),
            })
            .collect()
    };
    let mut notes = table.notes;
    let subject = if notes.is_empty() {
        String::new()
    } else {
        notes.remove(0)
    };
    Printed {
        ar,
        title: pick("جدول الرواتب", "Payroll table"),
        subject,
        mark,
        notes,
        bands: table.bands.into_iter().map(|(name, _)| name).collect(),
        columns,
        rows: table.rows.into_iter().map(text).collect(),
        total: text(table.total),
        repeated: 2,
        long_rows: false,
        foot: format!(
            "{} {}",
            pick("أُصدر في", "Made on"),
            figure(&documents::format_date(today))
        ),
    }
}

// --- the workbook -----------------------------------------------------------------------------------

fn build(table: &Table) -> Result<Vec<u8>, XlsxError> {
    let bold = Format::new().set_bold();
    let head = Format::new()
        .set_bold()
        .set_text_wrap()
        .set_align(FormatAlign::Center);
    let money = Format::new().set_num_format("#,##0.00");
    let total_money = Format::new().set_bold().set_num_format("#,##0.00");
    let mut workbook = Workbook::new();
    let sheet = workbook.add_worksheet();
    sheet.set_name(if table.ar {
        "الرواتب"
    } else {
        "Payroll"
    })?;
    sheet.set_right_to_left(table.ar);
    for (index, note) in table.notes.iter().enumerate() {
        sheet.write_string_with_format(row_num(index)?, 0, note, &bold)?;
    }
    // The bands over the columns they span (T-0235); a merged cell holds text only.
    let band_row = row_num(table.notes.len())?;
    let mut first = 0usize;
    for (text, span) in &table.bands {
        let span = (*span).max(1);
        let (from, to) = (col_num(first)?, col_num(first + span - 1)?);
        if from == to {
            sheet.write_string_with_format(band_row, from, text, &head)?;
        } else {
            sheet.merge_range(band_row, from, band_row, to, text, &head)?;
        }
        first += span;
    }
    let header = band_row + 1;
    for (index, (text, width)) in table.headers.iter().enumerate() {
        let col = col_num(index)?;
        sheet.write_string_with_format(header, col, text, &head)?;
        sheet.set_column_width(col, *width)?;
    }
    sheet.set_freeze_panes(header + 1, 2)?;
    for (index, cells) in table.rows.iter().enumerate() {
        write_row(sheet, header + row_num(index + 1)?, cells, None, &money)?;
    }
    let last = header + row_num(table.rows.len())?;
    if !table.rows.is_empty() {
        sheet.autofilter(header, 0, last, col_num(table.headers.len() - 1)?)?;
    }
    // Under the rows the filter sorts, so that it stays last.
    write_row(sheet, last + 1, &table.total, Some(&bold), &total_money)?;
    workbook.save_to_buffer()
}

fn write_row(
    sheet: &mut Worksheet,
    line: u32,
    cells: &[Cell],
    plain: Option<&Format>,
    money: &Format,
) -> Result<(), XlsxError> {
    for (index, cell) in cells.iter().enumerate() {
        let col = col_num(index)?;
        match cell {
            // Never `write()`: a generic write could turn "=…" into a formula.
            Cell::Text(text) => match plain {
                Some(format) => sheet.write_string_with_format(line, col, text, format)?,
                None => sheet.write_string(line, col, text)?,
            },
            Cell::Money(halalas) => {
                sheet.write_number_with_format(line, col, *halalas as f64 / 100.0, money)?
            }
            Cell::Int(value) => sheet.write_number(line, col, *value as f64)?,
            Cell::Empty => continue,
        };
    }
    Ok(())
}

fn col_num(index: usize) -> Result<u16, XlsxError> {
    u16::try_from(index).map_err(|_| XlsxError::RowColumnLimitError)
}

fn row_num(index: usize) -> Result<u32, XlsxError> {
    u32::try_from(index).map_err(|_| XlsxError::RowColumnLimitError)
}

#[cfg(test)]
mod tests {
    use std::io::{Cursor, Read};

    use kernel::Money;

    use super::*;
    use crate::payslips::PayslipFacts;

    fn line(code: &str, kind: LineKind, amount: i64) -> PayLine {
        PayLine {
            code: code.to_owned(),
            kind,
            amount,
            quantity: None,
            quantity_x100: None,
            unit: None,
            rate_bp: None,
            name_ar: None,
            name_en: None,
            overtime: None,
            correction: None,
            earlier_month: None,
            column_part: None,
            of_code: None,
            formula: None,
        }
    }

    fn slip(n: u128, lines: Vec<PayLine>) -> Payslip {
        let of = |kind| -> i64 {
            lines
                .iter()
                .filter(|line| line.kind == kind)
                .map(|line| line.amount)
                .sum()
        };
        let (gross, deductions) = (of(LineKind::Earning), of(LineKind::Deduction));
        Payslip {
            work_days: crate::work_days::work_days(30, 30, true, &[], None, Default::default()),
            id: Uuid::from_u128(100 + n),
            run_id: Uuid::nil(),
            employee_id: Uuid::from_u128(n),
            employee_code: format!("E{n}"),
            gosi_regime: None,
            days_in_period: 30,
            employed_days: 30,
            gross_amount: Money::from_halalas(gross),
            deduction_amount: Money::from_halalas(deductions),
            net_amount: Money::from_halalas(gross - deductions),
            employer_contribution: Money::from_halalas(of(LineKind::Employer)),
            lines,
            facts: PayslipFacts {
                employment: None,
                attendance: None,
                deduction_limit: None,
                absent_days: 0,
                late_minutes: 0,
                unpaid_leave_days: 0,
                days_x100: None,
                early_leave_minutes: 0,
                short_minutes: 0,
                missing_punch_days: 0,
                overtime_minutes: 0,
                attendance_computed_to: None,
                carried_forward: Vec::new(),
                sources: Vec::new(),
                component_names: Vec::new(),
                formula_stops: Vec::new(),
                insurable_wage: None,
                insurable_commission: None,
                gosi_basis: None,
                gosi_reduction: None,
                gosi_branches: Vec::new(),
                outside_run: Vec::new(),
                salary_changes: Vec::new(),
                words: 1,
            },
            warnings: Vec::new(),
            component_names: Vec::new(),
            payment: None,
            held_amount: None,
            social_insurance: None,
        }
    }

    fn slips() -> Vec<Payslip> {
        use LineKind::{Deduction, Earning, Employer};
        vec![
            slip(
                1,
                vec![
                    line("BASIC", Earning, 1_000_001),
                    line("HOUSING", Earning, 250_000),
                    line("BONUS", Earning, 10),
                    line("OVERTIME", Earning, 7_934),
                    line("GOSI_EMPLOYEE", Deduction, 121_875),
                    line("LATE", Deduction, 33),
                    line("LATE", Deduction, 34),
                    line("GOSI_EMPLOYER", Employer, 146_875),
                ],
            ),
            slip(2, vec![line("BASIC", Earning, 600_000)]),
        ]
    }

    fn column(column: RunTableColumnName) -> RunTableColumn {
        RunTableColumn {
            column,
            code: None,
            kind: None,
            loan_type_id: None,
            loan_type_rest: false,
            part: None,
        }
    }

    fn item(code: &str, kind: LineKind) -> RunTableColumn {
        RunTableColumn {
            column: RunTableColumnName::Item,
            code: Some(code.to_owned()),
            kind: Some(kind),
            loan_type_id: None,
            loan_type_rest: false,
            part: None,
        }
    }

    fn refusal(error: AppError) -> Vec<(String, String)> {
        error
            .details
            .into_iter()
            .map(|detail| (detail.field, detail.code))
            .collect()
    }

    #[test]
    fn the_amounts_of_a_row_and_the_total_are_exact() {
        let slips = slips();
        let shown: Vec<&Payslip> = slips.iter().collect();
        let columns = [
            column(RunTableColumnName::Net),
            column(RunTableColumnName::Basic),
            column(RunTableColumnName::Allowances),
            column(RunTableColumnName::Overtime),
            column(RunTableColumnName::Deductions),
            item("LATE", LineKind::Deduction),
            column(RunTableColumnName::Gosi),
            column(RunTableColumnName::WorkDays),
            column(RunTableColumnName::Difference),
        ];
        let names = HashMap::from([(
            Uuid::from_u128(1),
            EmployeeRef {
                id: Uuid::from_u128(1),
                employee_code: "E1".to_owned(),
                full_name_ar: "=سارة".to_owned(),
                full_name_en: "Sara".to_owned(),
            },
        )]);
        let facts = HashMap::new();
        let previous = HashMap::from([(Uuid::from_u128(1), 1_136_002_i64)]);
        let groups = Groups::of(&slips, &HashSet::new());
        let source = Source {
            month: "2026-11",
            ar: true,
            names: &names,
            facts: &facts,
            previous: Some(&previous),
            groups: &groups,
        };
        assert_eq!(
            row(&slips[0], &columns, &source),
            [
                Cell::Text("E1".to_owned()),
                Cell::Text("=سارة".to_owned()),
                Cell::Money(1_136_003),
                Cell::Money(1_000_001),
                Cell::Money(250_010),
                Cell::Money(7_934),
                Cell::Money(67),
                Cell::Money(67),
                Cell::Money(121_875),
                Cell::Int(30),
                Cell::Money(1),
            ]
        );
        let second = row(&slips[1], &columns, &source);
        assert_eq!(second[7], Cell::Empty, "he has no such item");
        assert_eq!(
            second[10],
            Cell::Text("ليس في مسير الشهر السابق".to_owned())
        );
        // Last month's run was started and never calculated (q514-1): nothing is said about anybody.
        assert_eq!(nets_of(&slips).map(|nets| nets.len()), Some(2));
        let source = Source {
            previous: None,
            ..source
        };
        assert_eq!(nets_of(&[]), None);
        assert_eq!(row(&slips[1], &columns, &source)[10], Cell::Empty);
        let sums = total(&shown, &columns, &groups, true);
        assert_eq!(sums[2], Cell::Money(1_736_003));
        assert_eq!(sums[3], Cell::Money(1_600_001));
        assert_eq!(sums[7], Cell::Money(67));
        assert_eq!(sums[9..], [Cell::Empty, Cell::Empty]);
        // Only those shown.
        assert_eq!(
            total(&shown[1..], &columns, &groups, true)[2],
            Cell::Money(600_000)
        );
    }

    /// T-0235: the totals of the groups per row and under the rows; fixed pay + additions = gross, exactly.
    #[test]
    fn the_totals_of_the_groups_add_up_to_gross() {
        let slips = slips();
        let shown: Vec<&Payslip> = slips.iter().collect();
        let groups = Groups::of(&slips, &HashSet::new());
        let columns = [
            column(RunTableColumnName::FixedPayTotal),
            column(RunTableColumnName::AdditionsTotal),
            column(RunTableColumnName::Gross),
            column(RunTableColumnName::DeductionsTotal),
            column(RunTableColumnName::Net),
        ];
        let money = |slip: &Payslip| -> Vec<Cell> {
            columns
                .iter()
                .map(|c| amount(slip, c, &groups).map_or(Cell::Empty, Cell::Money))
                .collect()
        };
        // BASIC + HOUSING; OVERTIME + BONUS; all earnings; GOSI + LATE; net.
        assert_eq!(
            money(&slips[0]),
            [
                Cell::Money(1_250_001),
                Cell::Money(7_944),
                Cell::Money(1_257_945),
                Cell::Money(121_942),
                Cell::Money(1_136_003),
            ]
        );
        assert_eq!(
            money(&slips[1]),
            [
                Cell::Money(600_000),
                Cell::Money(0),
                Cell::Money(600_000),
                Cell::Money(0),
                Cell::Money(600_000),
            ]
        );
        for slip in &slips {
            let cells: Vec<i64> = columns
                .iter()
                .map(|c| amount(slip, c, &groups).unwrap())
                .collect();
            assert_eq!(cells[0] + cells[1], cells[2]);
            assert_eq!(cells[2] - cells[3], cells[4]);
            assert_eq!(cells[2], slip.gross_amount.halalas());
        }
        assert_eq!(
            total(&shown, &columns, &groups, true)[2..],
            [
                Cell::Money(1_850_001),
                Cell::Money(7_944),
                Cell::Money(1_857_945),
                Cell::Money(121_942),
                Cell::Money(1_736_003),
            ]
        );
    }

    /// T-0235: the row above the header names the group of each run of columns.
    #[test]
    fn the_band_row_spans_the_columns_of_each_group() {
        let slips = slips();
        let groups = Groups::of(&slips, &HashSet::new());
        let columns = [
            column(RunTableColumnName::Department),
            item("BASIC", LineKind::Earning),
            item("HOUSING", LineKind::Earning),
            column(RunTableColumnName::FixedPayTotal),
            item("OVERTIME", LineKind::Earning),
            item("BONUS", LineKind::Earning),
            column(RunTableColumnName::AdditionsTotal),
            column(RunTableColumnName::Gross),
            item("GOSI_EMPLOYEE", LineKind::Deduction),
            item("LATE", LineKind::Deduction),
            column(RunTableColumnName::DeductionsTotal),
            column(RunTableColumnName::Net),
            column(RunTableColumnName::PaymentMethod),
        ];
        let row = bands(&columns, &groups, true);
        let found: Vec<(&str, usize)> = row.iter().map(|(t, s)| (t.as_str(), *s)).collect();
        assert_eq!(
            found,
            [
                ("الموظف", 3),
                ("الراتب الثابت", 3),
                ("الإضافات", 3),
                ("الاستحقاقات", 1),
                ("الخصومات", 3),
                ("الصرف", 2),
            ]
        );
        assert_eq!(
            row.iter().map(|(_, span)| span).sum::<usize>(),
            headers(&columns, &BTreeMap::new(), true).len(),
            "as wide as the header"
        );
        let english: Vec<String> = bands(&[], &groups, false)
            .into_iter()
            .map(|(text, _)| text)
            .collect();
        assert_eq!(english, ["Employee"]);
    }

    #[test]
    fn people_and_columns_outside_the_run_are_refused() {
        let slips = slips();
        let (one, two, other) = (Uuid::from_u128(1), Uuid::from_u128(2), Uuid::from_u128(9));
        let order: Vec<Uuid> = chosen(&slips, &[two, one])
            .unwrap()
            .iter()
            .map(|slip| slip.employee_id)
            .collect();
        assert_eq!(order, [two, one]);
        assert_eq!(
            refusal(chosen(&slips, &[one, other, one]).unwrap_err()),
            [
                ("employee_ids[1]".to_owned(), "NOT_IN_RUN".to_owned()),
                ("employee_ids[2]".to_owned(), "DUPLICATE".to_owned()),
            ]
        );
        let mut half = item("LATE", LineKind::Deduction);
        half.kind = None;
        let columns = [
            column(RunTableColumnName::Net),
            item("LATE", LineKind::Deduction),
            item("LATE", LineKind::Earning),
            item("GOSI_EMPLOYER", LineKind::Employer),
            half,
            column(RunTableColumnName::Net),
        ];
        let codes: Vec<String> =
            refusal(check_columns(&slips, &columns, &Groups::default()).unwrap_err())
                .into_iter()
                .map(|(field, code)| format!("{field} {code}"))
                .collect();
        assert_eq!(
            codes,
            [
                "columns[2] NOT_IN_RUN",
                "columns[3] NOT_ALLOWED",
                "columns[4] NOT_ALLOWED",
                "columns[5] DUPLICATE",
            ]
        );
        assert!(check_columns(&slips, &columns[..2], &Groups::default()).is_ok());
    }

    #[test]
    fn two_items_of_one_name_stay_two() {
        let items = BTreeMap::from([
            ("A".to_owned(), "بدل".to_owned()),
            ("B".to_owned(), "بدل".to_owned()),
            ("BASIC".to_owned(), "الراتب الأساسي".to_owned()),
            ("FINE".to_owned(), "مخالفة مرورية".to_owned()),
        ]);
        let columns = [
            item("BASIC", LineKind::Earning),
            item("A", LineKind::Earning),
            item("B", LineKind::Earning),
            item("A", LineKind::Deduction),
            item("FINE", LineKind::Deduction),
        ];
        let texts = |columns: &[RunTableColumn]| -> Vec<String> {
            headers(columns, &items, true)
                .into_iter()
                .skip(2)
                .map(|(text, _)| text)
                .collect()
        };
        // Where it belongs is said only for a name that is an addition and a deduction in the same file.
        assert_eq!(
            texts(&columns),
            [
                "الراتب الأساسي",
                "من البدلات والإضافات: بدل",
                "من البدلات والإضافات: بدل (2)",
                "من الخصومات: بدل",
                "مخالفة مرورية",
            ]
        );
        // An item of the company that is called like a column of the file.
        let items = BTreeMap::from([("TOTAL".to_owned(), "مجموع الخصومات".to_owned())]);
        let named = [
            item("TOTAL", LineKind::Deduction),
            column(RunTableColumnName::DeductionsTotal),
        ];
        let heads: Vec<String> = headers(&named, &items, true)
            .into_iter()
            .skip(2)
            .map(|(text, _)| text)
            .collect();
        assert_eq!(heads, ["من الخصومات: مجموع الخصومات", "مجموع الخصومات"]);
        assert_eq!(texts(&columns[..3]), ["الراتب الأساسي", "بدل", "بدل (2)"]);
    }

    /// A line that is a part of BASIC always says so; the other items keep their own rule beside it (q1047-6).
    #[test]
    fn a_part_of_basic_says_so_beside_an_item_named_like_a_column() {
        let items = BTreeMap::from([
            ("PAID_LEAVE_BASIC".to_owned(), "Annual leave".to_owned()),
            ("LEAVE_FINE".to_owned(), "Annual leave".to_owned()),
            ("TOTAL".to_owned(), "Total deductions".to_owned()),
        ]);
        let columns = [
            item("PAID_LEAVE_BASIC", LineKind::Earning),
            item("LEAVE_FINE", LineKind::Deduction),
            item("TOTAL", LineKind::Deduction),
            column(RunTableColumnName::DeductionsTotal),
        ];
        let fixed = headers(&columns[3..], &items, false).remove(2);
        assert_eq!(fixed.0, "Total deductions");
        assert_eq!(
            headers(&columns, &items, false)[2..],
            [
                ("Of basic: Annual leave".to_owned(), 24.0),
                // The name of a part is no second item of that name.
                ("Annual leave".to_owned(), 20.0),
                ("Of deductions: Total deductions".to_owned(), 20.0),
                fixed,
            ]
        );
    }

    #[test]
    fn the_workbook_has_numbers_and_no_formula() {
        let table = Table {
            ar: true,
            notes: vec!["=ملاحظة".to_owned(), "ب".to_owned()],
            bands: vec![("=الموظف".to_owned(), 2)],
            headers: vec![("الرقم".to_owned(), 10.0), ("الصافي".to_owned(), 10.0)],
            rows: vec![
                vec![Cell::Text("=1+1".to_owned()), Cell::Money(1_234_567)],
                vec![Cell::Text("@SUM(A1)".to_owned()), Cell::Money(-1)],
            ],
            total: vec![Cell::Text("الإجمالي".to_owned()), Cell::Money(1_234_566)],
        };
        let bytes = build(&table).unwrap();
        let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        let mut part = |name: &str| {
            let mut text = String::new();
            archive
                .by_name(name)
                .unwrap()
                .read_to_string(&mut text)
                .unwrap();
            text
        };
        let sheet = part("xl/worksheets/sheet1.xml");
        assert!(!sheet.contains("<f>"), "no formula cell may be written");
        assert!(sheet.contains("rightToLeft=\"1\""));
        for value in ["<v>12345.67</v>", "<v>-0.01</v>", "<v>12345.66</v>"] {
            assert!(sheet.contains(value), "{value} missing");
        }
        // Two notes, the bands in row 3, the header in row 4, two people, then the total outside the filter.
        assert!(sheet.contains("<autoFilter ref=\"A4:B6\"/>"));
        assert!(sheet.contains("<c r=\"B7\""));
        assert!(sheet.contains("<c r=\"A3\""));
        assert!(sheet.contains("<mergeCell ref=\"A3:B3\"/>"));
        let strings = part("xl/sharedStrings.xml");
        for text in ["=ملاحظة", "=1+1", "@SUM(A1)", "=الموظف"] {
            assert!(
                strings.contains(&format!("<t>{text}</t>")),
                "{text} missing"
            );
        }
    }

    /// q1145-4: the payout of a loan type says that it is one, beside its instalments and alone.
    #[test]
    fn the_payout_of_a_loan_type_has_a_name_of_its_own() {
        let of_type = |code: &str, kind: LineKind| RunTableColumn {
            loan_type_id: Some(Uuid::from_u128(7)),
            ..item(code, kind)
        };
        let payout = of_type("LOAN_PAYOUT", LineKind::Earning);
        let installment = of_type("LOAN_INSTALLMENT", LineKind::Deduction);
        for (ar, name, paid) in [
            (true, "سلفة سيارة", "صرف سلفة سيارة"),
            (false, "Car loan", "Car loan paid out"),
        ] {
            let columns = [payout.clone(), installment.clone()];
            let names: BTreeMap<String, String> = columns
                .iter()
                .map(|column| (column.name_key(), column.name_of_type(name, ar)))
                .collect();
            let heads = |columns: &[RunTableColumn]| -> Vec<String> {
                let heads = headers(columns, &names, ar).into_iter().skip(2);
                heads.map(|(text, _)| text).collect()
            };
            assert_eq!(heads(&columns), [paid, name]);
            assert_eq!(heads(&columns[..1]), [paid]);
            assert_eq!(heads(&columns[1..]), [name]);
        }
    }

    /// T-0278 S7: the full month's pay, the days before joining in columns of their own, and the row still adds up. A file
    /// without those columns says so.
    #[test]
    fn the_days_before_joining_have_columns_of_their_own() {
        use crate::calc::{JoinerDifference, joiner_lines};
        let slips = [slip(1, joiner_lines(JoinerDifference::OwnLines))];
        let groups = Groups::of(&slips, &HashSet::new());
        let (basic, allowance) = (
            item("JOINER_DIFFERENCE_BASIC", LineKind::Earning),
            item("JOINER_DIFFERENCE_ALLOWANCE", LineKind::Earning),
        );
        let columns = [
            column(RunTableColumnName::Basic),
            column(RunTableColumnName::Allowances),
            basic.clone(),
            allowance.clone(),
            column(RunTableColumnName::Gross),
            column(RunTableColumnName::FixedPayTotal),
        ];
        assert!(check_columns(&slips, &columns, &Groups::default()).is_ok());
        let cells: Vec<i64> = columns
            .iter()
            .map(|c| amount(&slips[0], c, &groups).unwrap())
            .collect();
        assert_eq!(
            cells,
            [516_129, 170_000, -483_871, -150_000, 686_129, 676_129]
        );
        assert_eq!(cells[0] + cells[1], cells[4]);
        let names = BTreeMap::from([(
            "JOINER_DIFFERENCE_BASIC".to_owned(),
            "New joiner proration".to_owned(),
        )]);
        assert_eq!(
            headers(std::slice::from_ref(&basic), &names, false)[2].0,
            "Of basic: New joiner proration"
        );
        assert_eq!(
            headers(std::slice::from_ref(&allowance), &names, false)[2].0,
            "Of allowances and additions: JOINER_DIFFERENCE_ALLOWANCE"
        );
        let shown: Vec<&Payslip> = slips.iter().collect();
        let said = |columns: &[RunTableColumn]| joiner_note(&shown, columns, true).is_some();
        assert!(!said(&columns));
        // The groups hold the days; an item of its own does not.
        assert!(!said(&columns[..3]) && !said(&columns[..1]));
        assert!(said(&[item("HOUSING", LineKind::Earning)]));
        assert!(said(&[
            item("BASIC", LineKind::Earning),
            columns[1].clone()
        ]));
        assert!(!said(&[basic, item("BASIC", LineKind::Earning)]));
        assert!(!said(&[column(RunTableColumnName::Net)]));
        // Nobody joined, or the difference is in the pay: nothing to say.
        let in_pay = [slip(1, joiner_lines(JoinerDifference::InPay))];
        let shown: Vec<&Payslip> = in_pay.iter().collect();
        let housing = [item("HOUSING", LineKind::Earning)];
        assert_eq!(joiner_note(&shown, &housing, true), None);
    }

    /// T-0280 S7: the days of annual leave in columns of their own, and the row still adds up.
    #[test]
    fn annual_leave_has_columns_of_its_own() {
        use crate::calc::{PaidLeaveDifference, leave_lines};
        let slips = [slip(1, leave_lines(PaidLeaveDifference::OwnLines))];
        let groups = Groups::of(&slips, &HashSet::new());
        let columns = [
            column(RunTableColumnName::Basic),
            column(RunTableColumnName::Allowances),
            item("PAID_LEAVE_BASIC", LineKind::Earning),
            item("PAID_LEAVE_ALLOWANCE", LineKind::Earning),
            column(RunTableColumnName::Gross),
            column(RunTableColumnName::FixedPayTotal),
        ];
        assert!(check_columns(&slips, &columns, &Groups::default()).is_ok());
        let cells: Vec<i64> = columns
            .iter()
            .map(|c| amount(&slips[0], c, &groups).unwrap())
            .collect();
        // A third of the month; the allowances with the bonus of 100.00.
        assert_eq!(
            cells,
            [1_000_000, 320_000, 333_333, 103_333, 1_320_000, 1_310_000]
        );
        assert_eq!(cells[0] + cells[1], cells[4]);
        let shown: Vec<&Payslip> = slips.iter().collect();
        assert_eq!(leave_note(&shown, &columns, true), None);
        assert_eq!(leave_note(&shown, &columns[..3], true), None);
        let housing = [item("HOUSING", LineKind::Earning)];
        assert!(leave_note(&shown, &housing, true).is_some());
        assert_eq!(joiner_note(&shown, &housing, true), None);
        // The days before a salary change have no column either: the note names it as the run does (q1145-2).
        let mut changed = leave_lines(PaidLeaveDifference::OwnLines);
        for line in &mut changed {
            if line.code == "PAID_LEAVE_ALLOWANCE" {
                line.code = "SALARY_CHANGE_ALLOWANCE".to_owned();
            }
        }
        let changed = [slip(1, changed)];
        let told: Vec<&Payslip> = changed.iter().collect();
        let note = |cut: bool| change_note(&told, &housing, cut, false).unwrap();
        assert!(note(true).contains("“Salary change adjustment”"));
        assert!(note(false).contains("“Retroactive salary increase adjustment”"));
        let in_pay = [slip(1, leave_lines(PaidLeaveDifference::InPay))];
        let shown: Vec<&Payslip> = in_pay.iter().collect();
        assert_eq!(leave_note(&shown, &housing, true), None);
    }

    /// T-0280 S7: the short table. BASIC and ALLOWANCES hold the lines that carry a part of them, so they add up to gross
    /// without a note. A line that is asked for as an item too changes nothing in its group, as an allowance does not.
    #[test]
    fn basic_and_allowances_add_up_to_gross() {
        use crate::calc::{JoinerDifference, PaidLeaveDifference, joiner_lines, leave_lines};
        let joiner = joiner_lines(JoinerDifference::OwnLines);
        let leave = leave_lines(PaidLeaveDifference::OwnLines);
        // Both in one month: the lines of the joiner with the leave lines of the other beside them.
        let mut both = joiner.clone();
        both.extend(
            leave
                .iter()
                .filter(|line| is_paid_leave(&line.code))
                .cloned(),
        );
        let (name, earning) = (column, LineKind::Earning);
        let short = [
            name(RunTableColumnName::Basic),
            name(RunTableColumnName::Allowances),
        ];
        // The days before a raise inside the month stand on lines of the same shape.
        let mut raised = leave.clone();
        for line in &mut raised {
            line.code = match line.code.as_str() {
                "PAID_LEAVE_BASIC" => "SALARY_CHANGE_BASIC".to_owned(),
                "PAID_LEAVE_ALLOWANCE" => "SALARY_CHANGE_ALLOWANCE".to_owned(),
                code => code.to_owned(),
            };
        }
        for (lines, parts) in [(joiner, 2), (leave, 2), (both, 4), (raised, 2)] {
            let slip = slip(1, lines);
            let gross = slip.gross_amount.halalas();
            let slips = [slip];
            let groups = Groups::of(&slips, &HashSet::new());
            let of = |column: &RunTableColumn| amount(&slips[0], column, &groups).unwrap();
            let groups_alone = [of(&short[0]), of(&short[1])];
            assert_eq!(groups_alone.iter().sum::<i64>(), gross);
            let shown: Vec<&Payslip> = slips.iter().collect();
            assert_eq!(joiner_note(&shown, &short, true), None);
            assert_eq!(leave_note(&shown, &short, true), None);
            assert_eq!(change_note(&shown, &short, false, true), None);

            let codes: std::collections::BTreeSet<&str> = slips[0]
                .lines
                .iter()
                .map(|line| line.code.as_str())
                .filter(|code| is_part_of_component(code))
                .collect();
            assert_eq!(codes.len(), parts);
            // With every one of them as an item beside the groups.
            let mut columns = short.to_vec();
            columns.extend(codes.into_iter().map(|code| item(code, earning)));
            assert!(check_columns(&slips, &columns, &Groups::default()).is_ok());
            let cells: Vec<i64> = columns.iter().map(of).collect();
            assert_eq!(cells[..2], groups_alone);
            assert!(cells[2..].iter().all(|amount| *amount != 0));
        }
    }

    /// T-0278: the basic salary and the allowances of earlier months, each in one column of the file, and the file of a payslip
    /// calculated before as it was.
    #[test]
    fn the_pay_of_earlier_months_has_a_column_for_each_part() {
        use crate::columns::tests::{as_before, of_earlier_months};
        use RunColumnPart::{Allowances, Basic};
        let (pay, raise) = ("EARLIER_MONTH_PAY", "CORRECTION_ADDED");
        let of = |code: &str, part| RunTableColumn {
            part,
            ..item(code, LineKind::Earning)
        };
        let cells = |slip: &Payslip, columns: &[RunTableColumn]| -> Vec<i64> {
            let groups = Groups::of(std::slice::from_ref(slip), &HashSet::new());
            check_columns(std::slice::from_ref(slip), columns, &groups).unwrap();
            let cells = columns
                .iter()
                .map(|one| amount(slip, one, &groups).unwrap());
            cells.collect()
        };
        let totals = [
            column(RunTableColumnName::FixedPayTotal),
            column(RunTableColumnName::AdditionsTotal),
            column(RunTableColumnName::Gross),
            column(RunTableColumnName::Basic),
            column(RunTableColumnName::Allowances),
            column(RunTableColumnName::Overtime),
            column(RunTableColumnName::Net),
        ];
        let now = of_earlier_months();
        let items = [
            item("BASIC", LineKind::Earning),
            item("HOUSING", LineKind::Earning),
            of(raise, Some(Basic)),
            of(raise, Some(Allowances)),
            of(pay, Some(Basic)),
            of(pay, Some(Allowances)),
            item("OVERTIME", LineKind::Earning),
            of(raise, None),
        ];
        let own = cells(&now, &items);
        assert_eq!(
            own,
            [600_000, 150_000, 70_000, 10_000, 200_001, 50_005, 7, 9_400]
        );
        let sums = cells(&now, &totals);
        assert_eq!(sums[0], own[..6].iter().sum::<i64>());
        assert_eq!(sums[1], own[6..].iter().sum::<i64>());
        assert_eq!(sums[2], own.iter().sum::<i64>());
        assert_eq!(sums[3], 600_000 + 70_000 + 200_001);
        assert_eq!(sums[3] + sums[4] + sums[5], sums[2]);
        assert_eq!(sums[6], sums[2] - 30_000);

        let groups = Groups::of(std::slice::from_ref(&now), &HashSet::new());
        let named = bands(&items, &groups, false);
        assert_eq!(
            named,
            [
                ("Employee".to_owned(), 2),
                ("Fixed pay".to_owned(), 6),
                ("Additions".to_owned(), 2)
            ]
        );

        // As before: one column of each code, among the additions, and no part to ask for.
        let old = as_before(&now);
        assert_eq!(
            cells(&old, &[of(raise, None), of(pay, None)]),
            [89_400, 250_006]
        );
        let before = cells(&old, &totals);
        assert_eq!(before[..2], [750_000, 7 + 89_400 + 250_006]);
        assert_eq!((before[2], before[6]), (sums[2], sums[6]));
        assert_eq!(before[3], 600_000);

        let refused = |slip: &Payslip, columns: &[RunTableColumn]| {
            let groups = Groups::of(std::slice::from_ref(slip), &HashSet::new());
            let error = check_columns(std::slice::from_ref(slip), columns, &groups).unwrap_err();
            refusal(error)
        };
        let at = |n: usize, code: &str| (format!("columns[{n}]"), code.to_owned());
        assert_eq!(
            refused(&old, &[of(pay, Some(Basic))]),
            [at(0, "NOT_IN_RUN")]
        );
        let total_of_part = RunTableColumn {
            part: Some(Basic),
            ..column(RunTableColumnName::Gross)
        };
        // Every line of this code has a part: without one there is no such column, and never the whole.
        assert_eq!(
            refused(
                &now,
                &[
                    of(pay, None),
                    total_of_part,
                    of(raise, Some(Basic)),
                    of(raise, Some(Basic)),
                    of("HOUSING", Some(Allowances)),
                ]
            ),
            [
                at(0, "NOT_IN_RUN"),
                at(1, "NOT_ALLOWED"),
                at(3, "DUPLICATE"),
                at(4, "NOT_IN_RUN")
            ]
        );
    }
}
