//! The bank salary file of a run in the Saudi WPS layout (card T-0244 S9a; HRSD "WPS Wages File Specification" and the
//! Mudad wage protection user guide, knowledge/payroll-exports-and-part-time.md §3.1 and §8.1). It replaces the UAE
//! "SIF" layout (`EDR` / `SCR`) the module had before (issue 2026-12-27 wps-layout-and-gosi-regime).
//!
//! The file is a text file, values separated by TAB, CRLF line ends, one language per file, SAR only. A header group
//! (a row of tags, then one row of values) and a content group (a row of tags, then one row per paid employee). The
//! columns the bank fills (`[FILE-REJCDE]`, `[RET-CODE]`, `[TRN-REF]`, `[TRN-STATUS]`, `[TRN-DATE]`) are left empty.
//!
//! ```text
//! [DEST-ID]  [ESTB-ID]  [BANK-ACC]  [32A-CCY]  [32A-VAL]  [32A-AMT]  [D-DATE]  [FILE-REF]  [FILE-REJCDE]  [MOL-ESTBID]
//! [32B-AMT]  [59-ACC]  [59-NAME]  [57-BANK]  [70-DET]  [RET-CODE]  [MOL-BAS]  [MOL-HAL]  [MOL-OEA]  [MOL-DED]  [MOL-ID]
//!            [TRN-REF]  [TRN-STATUS]  [TRN-DATE]
//! ```
//! - amounts in SAR with two decimals and a dot, formatted from integer halalas (never through a float); dates
//!   Gregorian `YYYYMMDD`; `[32A-AMT]` = the sum of `[32B-AMT]`;
//! - every row: `[32B-AMT]` (net) = `[MOL-BAS]` + `[MOL-HAL]` + `[MOL-OEA]` − `[MOL-DED]`, from the payslip lines: BASIC,
//!   HOUSING, every other earning, every deduction (the GOSI share, absences, loans, penalties…). The line of the days
//!   before joining is taken off the earning it belongs to, so each part is what is paid. A payslip whose lines
//!   do not add up to its net is left out (SPLIT_MISMATCH) rather than sent wrong. A SETTLEMENTS file (money other than
//!   the month's wage) has basic 0: the basic part goes to other earnings (Mudad guide, R-MD-05);
//! - `[59-ACC]`: the Saudi IBAN, the payroll card's 20-digit number, or the foreign account; `[57-BANK]`: empty for a
//!   Saudi IBAN and a payroll card (the bank reads the beneficiary bank from the IBAN; the SARIE id table of the HRSD
//!   specification is not in the system yet), the SWIFT BIC or else the name of a foreign bank;
//! - `[FILE-REF]` (unique per establishment for ever; a duplicate is rejected by the bank): 16 hex characters derived
//!   from the run, the wage type, the value date and the people in the file. The same file asked again gets the same
//!   reference, so a second upload of it is refused by the bank instead of paying twice; another value date or other
//!   people make a new one.
//!
//! Who is in it: people of the run whose salary goes to a bank account in the Kingdom, a payroll card or a foreign
//! account with what the bank needs, an identity number and a net above zero. Everyone else is listed in `skipped` with
//! a typed reason (cash, a missing account, already paid, paid with a later salary…), never silently dropped.
//!
//! EXPORT ONLY: the file is returned to the caller, who takes it to the bank; the bank pays, signs the processed file
//! and that one is uploaded to Mudad (the system never sends anything). Only a LOCKED run can be exported, and
//! whoever is recorded as paid is left out, so no second payday pays him again (T-0150). The file carries account
//! and identity numbers: it is never logged or stored; the audit row holds counts, the wage type and the reference.
//! Each bank may ask for more than these minimum fields: VERIFY with the payroll bank before production use.

use std::collections::{BTreeSet, HashMap};

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{Duration, NaiveDate};
use db::TenantTx;
use kernel::{AppError, CivilDate, Money};
use people::payroll::PayAccount;
use people::payroll_details::SalaryDestination;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::calc::LineKind;
use crate::group_rights::{GroupRight, on_run};
use crate::payments::not_to_send;
use crate::payslips::{Payslip, payslips_of};
use crate::runs::{PayrollRun, RunStatus, load, lock_status};
use crate::transfers::{FileBefore, ForFile};
use crate::{Payroll, conflict, field_error, invalid, query_failed};

pub const WPS_EXPORTED: Action = Action::new("payroll.run.export_wps");

/// Why an employee is left out of the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SkipReason {
    /// Net pay is zero or negative.
    NetNotPositive,
    /// His salary goes to a bank account in the Kingdom and no IBAN is on file.
    NoIban,
    NoIdNumber,
    /// His payment is already recorded (T-0150).
    AlreadyPaid,
    /// His salary goes with a later one that is not locked yet. Once it is, this month's file has him again (T-0150).
    WithLaterSalary,
    /// He is paid in cash (the company's recorded exemption, Art. 90): not through the bank file (T-0244 S8).
    Cash,
    /// His payroll card or foreign account has no number, or the foreign account no bank (T-0244 S8).
    MissingAccount,
    /// The payslip's lines do not add up to its net: basic + housing + other earnings − deductions ≠ net (T-0244 S9).
    SplitMismatch,
    /// A prepared transfer has him, ask for its file (T-0261).
    InTransfer,
}

impl SkipReason {
    /// As it is sent.
    const fn code(self) -> &'static str {
        match self {
            SkipReason::NetNotPositive => "NET_NOT_POSITIVE",
            SkipReason::NoIban => "NO_IBAN",
            SkipReason::NoIdNumber => "NO_ID_NUMBER",
            SkipReason::AlreadyPaid => "ALREADY_PAID",
            SkipReason::WithLaterSalary => "WITH_LATER_SALARY",
            SkipReason::Cash => "CASH",
            SkipReason::MissingAccount => "MISSING_ACCOUNT",
            SkipReason::SplitMismatch => "SPLIT_MISMATCH",
            SkipReason::InTransfer => "IN_TRANSFER",
        }
    }
}

/// The kind of money in the file (the Mudad upload asks the same).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum WageType {
    /// The month's wage.
    #[default]
    Wages,
    /// Money other than the month's wage (late wages, overtime paid apart, housing paid in advance): basic is 0.
    Settlements,
}

impl WageType {
    pub(crate) const fn db_value(self) -> &'static str {
        match self {
            WageType::Wages => "WAGES",
            WageType::Settlements => "SETTLEMENTS",
        }
    }

    pub(crate) fn from_db(value: &str) -> Option<WageType> {
        [WageType::Wages, WageType::Settlements]
            .into_iter()
            .find(|kind| kind.db_value() == value)
    }
}

/// The one language of the names and the description in the file.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum FileLanguage {
    Ar,
    #[default]
    En,
}

/// Whom the bank file is for, and how.
#[derive(Debug, Clone, Default, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct WpsFileInput {
    /// Employees of the run; omit for everyone. 400 `employee_ids` REQUIRED (an empty list);
    /// `employee_ids[n]` NOT_IN_RUN.
    #[serde(default)]
    pub employee_ids: Option<Vec<Uuid>>,
    /// The day the bank pays (`[32A-VAL]`). Omit for today (Saudi time); for a transfer whose file was made before,
    /// for the day of that file. 400 `value_date` IN_THE_PAST.
    #[serde(default)]
    pub value_date: Option<CivilDate>,
    /// Omit for WAGES; for a transfer whose file was made before, for the kind of that file.
    #[serde(default)]
    pub wage_type: Option<WageType>,
    /// Names and description in Arabic or English; omit for EN.
    #[serde(default)]
    pub language: Option<FileLanguage>,
    /// Only the people of this PREPARED transfer of the run (T-0261); not with `employee_ids` (400 `transfer_id` NOT_ALLOWED).
    /// 400 `transfer_id` NOT_IN_RUN; 409 `transfer_id` NOT_PREPARED; whom the file leaves out (`skipped`, with the
    /// reason) leaves the transfer too and is to be paid again, because paying the transfer pays everybody in it; 409
    /// `people[<employee id>]` with the reason when nobody would be left. Made again, it pays the same people: 409
    /// `transfer_id` BANK_FILE_EXPORTED and `people[<employee id>]` with the reason when it would leave somebody out who was in
    /// the file before (repair his data, or cancel the transfer). Without it, people of a prepared transfer are left out
    /// (IN_TRANSFER).
    #[serde(default)]
    pub transfer_id: Option<Uuid>,
    /// With `transfer_id`: true = the person knows that a bank file of this transfer was made before and may be at
    /// the bank, and makes another one. Another `value_date` or `wage_type` is a new file for the bank, which would
    /// pay both; without this it is 409 `acknowledge_bank_file` BANK_FILE_EXPORTED. The same file again needs none.
    /// Default false.
    #[serde(default)]
    pub acknowledge_bank_file: bool,
}

/// The chosen people only; all of them must be in the run.
fn choose(mut payslips: Vec<Payslip>, chosen: Option<&[Uuid]>) -> Result<Vec<Payslip>, AppError> {
    let Some(chosen) = chosen else {
        return Ok(payslips);
    };
    if chosen.is_empty() {
        return Err(invalid("employee_ids", "REQUIRED"));
    }
    let in_run: BTreeSet<Uuid> = payslips.iter().map(|p| p.employee_id).collect();
    let missing: Vec<_> = chosen
        .iter()
        .enumerate()
        .filter(|(_, id)| !in_run.contains(*id))
        .map(|(index, _)| field_error(format!("employee_ids[{index}]"), "NOT_IN_RUN"))
        .collect();
    if !missing.is_empty() {
        return Err(AppError::validation(missing));
    }
    let chosen: BTreeSet<Uuid> = chosen.iter().copied().collect();
    payslips.retain(|p| chosen.contains(&p.employee_id));
    Ok(payslips)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct WpsSkipped {
    pub employee_id: Uuid,
    pub employee_code: String,
    pub reason: SkipReason,
}

/// A header field of the file the establishment has not recorded (the file is still made; the bank will refuse or
/// ask for it).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum WpsHeaderGap {
    /// `[DEST-ID]`: the SARIE id of the payroll bank (legal entity `payroll_bank_sarie_id`).
    PayrollBank,
    /// `[ESTB-ID]`: the establishment's id at that bank (legal entity `bank_establishment_id`).
    BankEstablishmentId,
    /// `[BANK-ACC]`: the account to debit (legal entity payroll IBAN, T-0116 q788-2).
    EstablishmentAccount,
    /// `[MOL-ESTBID]`: the MHRSD establishment number (legal entity `mhrsd_office_code` + `mhrsd_sequence`).
    MhrsdEstablishmentNumber,
}

/// The generated file (personal data: account and identity numbers).
#[derive(Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct WpsFile {
    /// `WPS_<establishment>_<YYYY-MM>_<file reference>.txt`.
    pub file_name: String,
    /// `text/plain`.
    pub content_type: String,
    /// The file text: TAB separated, CRLF line ends.
    pub content: String,
    /// Employee rows in the file.
    pub record_count: i32,
    /// Sum of the rows' net amounts (halalas) = the header total.
    pub total_amount: Money,
    /// Employees left out of the file.
    pub skipped: Vec<WpsSkipped>,
    /// `[FILE-REF]`: 16 hex characters (see the module). T-0244 S9: always sent (not required in the contract so that
    /// older clients and mocks stay valid), as the three below.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub file_reference: String,
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub wage_type: WageType,
    /// The value date of the file (`[32A-VAL]`).
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub value_date: CivilDate,
    /// Header fields the establishment has not recorded.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub header_gaps: Vec<WpsHeaderGap>,
}

impl std::fmt::Debug for WpsFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WpsFile")
            .field("file_name", &self.file_name)
            .field("record_count", &self.record_count)
            .field("content", &"<redacted>")
            .finish_non_exhaustive()
    }
}

/// The header values before formatting (the establishment account is a bank account number: never in `Debug`).
#[derive(Clone, PartialEq, Eq)]
pub struct WpsHeader {
    pub payroll_bank: String,
    pub bank_establishment_id: String,
    pub establishment_account: String,
    pub value_date: NaiveDate,
    pub reference: String,
    pub mhrsd_establishment_no: String,
}

impl std::fmt::Debug for WpsHeader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WpsHeader")
            .field("payroll_bank", &self.payroll_bank)
            .field("bank_establishment_id", &self.bank_establishment_id)
            .field("value_date", &self.value_date)
            .field("reference", &self.reference)
            .finish_non_exhaustive()
    }
}

/// One employee row before formatting (personal data).
#[derive(Clone, PartialEq, Eq)]
pub struct WpsRow {
    pub account: String,
    pub name: String,
    /// Empty, a SWIFT BIC or a bank name.
    pub bank: String,
    pub description: String,
    pub split: Split,
    pub id_number: String,
}

/// The parts of a net amount, halalas: basic + housing + other − deductions = net.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Split {
    pub basic: i64,
    pub housing: i64,
    pub other: i64,
    pub deductions: i64,
}

impl Split {
    pub const fn net(self) -> i64 {
        self.basic + self.housing + self.other - self.deductions
    }

    pub const fn earnings(self) -> i64 {
        self.basic + self.housing + self.other
    }
}

/// The parts of a payslip's net as the WPS file carries them (module docs).
pub fn split(payslip: &Payslip, wage_type: WageType) -> Split {
    let mut parts = Split::default();
    for line in &payslip.lines {
        // The days before joining belong to the wage they are of: the file carries what is paid (T-0278 S7).
        match (line.kind, line.component()) {
            (LineKind::Earning, "BASIC") => parts.basic += line.amount,
            (LineKind::Earning, "HOUSING") => parts.housing += line.amount,
            (LineKind::Earning, _) => parts.other += line.amount,
            (LineKind::Deduction, _) => parts.deductions += line.amount,
            (LineKind::Employer, _) => {}
        }
    }
    if wage_type == WageType::Settlements {
        parts.other += parts.basic;
        parts.basic = 0;
    }
    parts
}

/// SAR with two decimals from halalas (`123456` → `1234.56`).
pub fn sar(halalas: i64) -> String {
    let sign = if halalas < 0 { "-" } else { "" };
    let abs = halalas.unsigned_abs();
    format!("{sign}{}.{:02}", abs / 100, abs % 100)
}

/// A free text as one TAB-separated value: no TAB or line break, at most `max` characters.
fn field(value: &str, max: usize) -> String {
    value
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(max)
        .collect::<String>()
        .trim()
        .to_owned()
}

const HEADER_TAGS: [&str; 10] = [
    "[DEST-ID]",
    "[ESTB-ID]",
    "[BANK-ACC]",
    "[32A-CCY]",
    "[32A-VAL]",
    "[32A-AMT]",
    "[D-DATE]",
    "[FILE-REF]",
    "[FILE-REJCDE]",
    "[MOL-ESTBID]",
];

const CONTENT_TAGS: [&str; 14] = [
    "[32B-AMT]",
    "[59-ACC]",
    "[59-NAME]",
    "[57-BANK]",
    "[70-DET]",
    "[RET-CODE]",
    "[MOL-BAS]",
    "[MOL-HAL]",
    "[MOL-OEA]",
    "[MOL-DED]",
    "[MOL-ID]",
    "[TRN-REF]",
    "[TRN-STATUS]",
    "[TRN-DATE]",
];

/// Renders the file: the header tags and values, then the content tags and one row per employee; CRLF line ends.
pub fn render(header: &WpsHeader, rows: &[WpsRow]) -> String {
    let total: i64 = rows.iter().map(|row| row.split.net()).sum();
    let line = |values: &[String]| format!("{}\r\n", values.join("\t"));
    let tags = |tags: &[&str]| line(&tags.iter().map(|t| (*t).to_owned()).collect::<Vec<_>>());
    let mut text = tags(&HEADER_TAGS);
    text.push_str(&line(&[
        field(&header.payroll_bank, 12),
        field(&header.bank_establishment_id, 24),
        field(&header.establishment_account, 34),
        "SAR".to_owned(),
        header.value_date.format("%Y%m%d").to_string(),
        sar(total),
        String::new(),
        field(&header.reference, 16),
        String::new(),
        field(&header.mhrsd_establishment_no, 17),
    ]));
    text.push_str(&tags(&CONTENT_TAGS));
    for row in rows {
        text.push_str(&line(&[
            sar(row.split.net()),
            field(&row.account, 34),
            field(&row.name, 140),
            field(&row.bank, 140),
            field(&row.description, 140),
            String::new(),
            sar(row.split.basic),
            sar(row.split.housing),
            sar(row.split.other),
            sar(row.split.deductions),
            field(&row.id_number, 10),
            String::new(),
            String::new(),
            String::new(),
        ]));
    }
    text
}

/// Why the bank file leaves a person out who is not paid yet, the reason it names first; empty = he is in it. The
/// check before the month ([`crate::month`]) and the Mudad pre-check ([`crate::mudad`]) ask the same.
pub(crate) fn skip_reasons(
    net: Money,
    destination: SalaryDestination,
    account_complete: bool,
    has_id_number: bool,
) -> Vec<SkipReason> {
    let missing = match destination {
        SalaryDestination::Cash => Some(SkipReason::Cash),
        _ if account_complete => None,
        SalaryDestination::BankAccountKsa => Some(SkipReason::NoIban),
        _ => Some(SkipReason::MissingAccount),
    };
    [
        (net.halalas() <= 0).then_some(SkipReason::NetNotPositive),
        missing,
        (!has_id_number).then_some(SkipReason::NoIdNumber),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// Today in Saudi Arabia (UTC+03:00 all year, no DST).
pub(crate) fn saudi_today(module: &Payroll) -> NaiveDate {
    (module.attendance.now() + Duration::hours(3)).date_naive()
}

/// The words of `[70-DET]`.
fn description(language: FileLanguage, wage_type: WageType, month: &str) -> String {
    match (language, wage_type) {
        (FileLanguage::En, WageType::Wages) => format!("Salary {month}"),
        (FileLanguage::En, WageType::Settlements) => format!("Settlement {month}"),
        (FileLanguage::Ar, WageType::Wages) => format!("راتب {month}"),
        (FileLanguage::Ar, WageType::Settlements) => format!("مستحقات {month}"),
    }
}

/// `[FILE-REF]` of a file: 16 upper-case hex characters of a SHA-256 over the run, the wage type, the value date and
/// the people (module docs). Computed by the database (no hashing dependency here).
async fn file_reference(
    tx: &mut TenantTx,
    run_id: Uuid,
    wage_type: WageType,
    value_date: NaiveDate,
    people: &[Uuid],
) -> Result<String, AppError> {
    let mut sorted = people.to_vec();
    sorted.sort_unstable();
    let ids: Vec<String> = sorted.iter().map(|id| id.simple().to_string()).collect();
    let basis = format!(
        "{}|{}|{}|{}",
        run_id.simple(),
        wage_type.db_value(),
        value_date.format("%Y%m%d"),
        ids.join(",")
    );
    sqlx::query_scalar("SELECT upper(substr(encode(sha256(convert_to($1, 'UTF8')), 'hex'), 1, 16))")
        .bind(basis)
        .fetch_one(&mut **tx)
        .await
        .map_err(query_failed("make the wps file reference"))
}

/// The person's account as `[59-ACC]` and `[57-BANK]`.
fn account_fields(account: &PayAccount) -> (String, String) {
    match account {
        PayAccount::Iban(iban) => (iban.clone(), String::new()),
        PayAccount::PayrollCard(number) => (number.clone(), String::new()),
        PayAccount::Foreign {
            account,
            bic,
            bank_name,
        } => (
            account.clone(),
            bic.clone()
                .or_else(|| bank_name.clone())
                .unwrap_or_default(),
        ),
    }
}

/// Needs `payroll.run.export`. 404 unknown run; 409 `status` RUN_NOT_LOCKED unless LOCKED; 400 `value_date`
/// IN_THE_PAST. Of a transfer see [`WpsFileInput`]. Audited (counts, wage type and reference only).
pub async fn export(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    run_id: Uuid,
    input: &WpsFileInput,
) -> Result<WpsFile, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    on_run(&mut tx, caller, GroupRight::Export, run_id).await?;
    let today = saudi_today(module);
    if input.transfer_id.is_some() && input.employee_ids.is_some() {
        return Err(invalid("transfer_id", "NOT_ALLOWED"));
    }
    if input.transfer_id.is_none() {
        day_and_kind(input, today, None)?;
    }
    let language = input.language.unwrap_or_default();
    // Row-locked: a reopening (T-0244 S2) waits for the export, or the export finds the run open.
    if let Some(transfer) = input.transfer_id {
        crate::transfers::lock_for_file(&mut tx, run_id, transfer).await?;
    }
    let run = lock_status(&mut tx, run_id).await?;
    if run.status != RunStatus::Locked {
        return Err(conflict(
            "The bank file is made after the payroll run is locked.",
            "status",
            "RUN_NOT_LOCKED",
        ));
    }
    let transfer = match input.transfer_id {
        None => None,
        Some(id) => Some((id, crate::transfers::for_file(&mut tx, run_id, id).await?)),
    };
    let before = transfer.as_ref().and_then(|(_, found)| found.before);
    let (value_date, wage_type) = day_and_kind(input, today, before)?;
    let entity = tenancy::legal_entities::payroll_header(&mut tx, run.legal_entity_id)
        .await?
        .ok_or_else(AppError::internal)?;
    let establishment_account = tenancy::legal_entities::payroll_iban(
        &mut tx,
        module.keyring.as_deref(),
        run.legal_entity_id,
    )
    .await?
    .unwrap_or_default();
    let (rows, skipped, of_runs) = match transfer {
        None => {
            let payslips = payslips_of(&mut tx, run_id, None).await?;
            let payslips = choose(payslips, input.employee_ids.as_deref())?;
            let words = (wage_type, language);
            let (rows, skipped) = rows_of(module, &mut tx, &run, &payslips, words, None).await?;
            (rows, skipped, Vec::new())
        }
        Some(transfer) => {
            let how = (value_date, wage_type, language);
            rows_of_transfer(module, &mut tx, &run, transfer, how).await?
        }
    };
    let paid: Vec<Uuid> = rows.iter().map(|(id, _)| *id).collect();
    let reference = file_reference(&mut tx, run_id, wage_type, value_date, &paid).await?;
    let header = WpsHeader {
        payroll_bank: entity.payroll_bank_sarie_id.clone().unwrap_or_default(),
        bank_establishment_id: entity.bank_establishment_id.clone().unwrap_or_default(),
        establishment_account,
        value_date,
        reference: reference.clone(),
        mhrsd_establishment_no: entity.mhrsd_establishment_no.clone().unwrap_or_default(),
    };
    let header_gaps: Vec<WpsHeaderGap> = [
        (header.payroll_bank.is_empty(), WpsHeaderGap::PayrollBank),
        (
            header.bank_establishment_id.is_empty(),
            WpsHeaderGap::BankEstablishmentId,
        ),
        (
            header.establishment_account.is_empty(),
            WpsHeaderGap::EstablishmentAccount,
        ),
        (
            header.mhrsd_establishment_no.is_empty(),
            WpsHeaderGap::MhrsdEstablishmentNumber,
        ),
    ]
    .into_iter()
    .filter_map(|(missing, gap)| missing.then_some(gap))
    .collect();
    let rows: Vec<WpsRow> = rows.into_iter().map(|(_, row)| row).collect();
    let content = render(&header, &rows);
    let total: i64 = rows.iter().map(|row| row.split.net()).sum();
    let record_count = i32::try_from(rows.len()).unwrap_or(i32::MAX);
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: WPS_EXPORTED,
            entity_type: "payroll_run",
            entity_id: Some(run_id),
            before: None,
            after: Some(json!({
                "transfer_id": input.transfer_id, "acknowledged_bank_file": input.acknowledge_bank_file,
                "record_count": record_count, "total_amount": total, "skipped": skipped.len(),
                "wage_type": wage_type, "file_reference": reference, "value_date": CivilDate::from_naive(value_date),
            })),
        },
    )
    .await?;
    // A reopening after this export must say so (T-0244 S2, d776-5); of a transfer, also the earlier months in it.
    let runs: Vec<Uuid> = of_runs.into_iter().chain([run_id]).collect();
    sqlx::query(
        "UPDATE payroll_runs SET wps_exported_at = now() WHERE tenant_id = $1 AND id = ANY($2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&runs)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("record the bank file export"))?;
    tx.commit().await?;
    let establishment = header
        .mhrsd_establishment_no
        .replace(|c: char| !c.is_ascii_alphanumeric() && c != '-', "");
    let establishment = if establishment.is_empty() {
        "UNKNOWN".to_owned()
    } else {
        establishment
    };
    Ok(WpsFile {
        file_name: format!("WPS_{establishment}_{}_{reference}.txt", run.month),
        content_type: "text/plain".to_owned(),
        content,
        record_count,
        total_amount: Money::from_halalas(total),
        skipped,
        file_reference: reference,
        wage_type,
        value_date: CivilDate::from_naive(value_date),
        header_gaps,
    })
}

/// The value date and the kind of money of a file. A transfer keeps those of its file `before`, also when that day is over: the same file
/// has the same reference, and the bank refuses it the second time. Another day or kind is another file, and the bank would pay both:
/// 409 `acknowledge_bank_file` BANK_FILE_EXPORTED until somebody says that he knows (q1171-1).
fn day_and_kind(
    input: &WpsFileInput,
    today: NaiveDate,
    before: Option<FileBefore>,
) -> Result<(NaiveDate, WageType), AppError> {
    let kept = before.and_then(|file| file.of);
    let asked = input.value_date.map(|date| date.as_naive());
    let value_date = asked.or(kept.map(|(day, _)| day)).unwrap_or(today);
    let wage_type = input
        .wage_type
        .or(kept.map(|(_, kind)| kind))
        .unwrap_or_default();
    if kept == Some((value_date, wage_type)) {
        return Ok((value_date, wage_type));
    }
    if value_date < today {
        return Err(invalid("value_date", "IN_THE_PAST"));
    }
    if before.is_some() && !input.acknowledge_bank_file {
        return Err(conflict(
            "A bank file of this transfer was made before and may be at the bank. This is another one, and the bank would pay both.",
            "acknowledge_bank_file",
            crate::reopen::BANK_FILE_EXPORTED,
        ));
    }
    Ok((value_date, wage_type))
}

/// The file rows of a prepared transfer, and the runs they are of. A salary of an earlier month is in it with its own month, beside those of `run`.
async fn rows_of_transfer(
    module: &Payroll,
    tx: &mut TenantTx,
    run: &PayrollRun,
    (transfer, found): (Uuid, ForFile),
    (value_date, wage_type, language): (NaiveDate, WageType, FileLanguage),
) -> Result<(Vec<(Uuid, WpsRow)>, Vec<WpsSkipped>, Vec<Uuid>), AppError> {
    let words = (wage_type, language);
    let (mut rows, mut skipped, mut runs) = (Vec::new(), Vec::new(), Vec::new());
    let mut left_out = Vec::new();
    for (run_id, people) in found.by_run {
        let of_earlier;
        let its_run = if run_id == run.id {
            run
        } else {
            of_earlier = load(tx, run_id).await?.ok_or_else(AppError::internal)?;
            &of_earlier
        };
        let mut payslips = payslips_of(tx, run_id, None).await?;
        payslips.retain(|payslip| people.contains(&payslip.employee_id));
        let (more, left) = rows_of(module, tx, its_run, &payslips, words, Some(transfer)).await?;
        rows.extend(more);
        left_out.extend(left.iter().map(|one| (run_id, one.employee_id)));
        skipped.extend(left);
        runs.push(run_id);
    }
    let refused = skipped.iter().map(|one: &WpsSkipped| {
        field_error(format!("people[{}]", one.employee_id), one.reason.code())
    });
    // Who is in it still was in the file before, and the bank may have that one: taken out now he would be open and paid twice (q1153-8).
    if found.before.is_some() && !skipped.is_empty() {
        let mut error = conflict(
            "The bank file of this transfer was made before and may be at the bank. Made again it must pay the same people.",
            "transfer_id",
            crate::reopen::BANK_FILE_EXPORTED,
        );
        error.details.extend(refused);
        return Err(error);
    }
    // Nobody is left: no file, and the transfer stays as it is.
    if rows.is_empty() {
        return Err(crate::payments::refused_people(refused.collect()));
    }
    // Paying the transfer pays everybody in it: whom its file leaves out is no longer in it, and is open again (q1153-2).
    let of = (value_date, wage_type);
    crate::transfers::file_made(tx, transfer, of, &left_out).await?;
    Ok((rows, skipped, runs))
}

/// The file rows of `payslips` (by employee id) and the people left out, with their reason.
async fn rows_of(
    module: &Payroll,
    tx: &mut TenantTx,
    run: &PayrollRun,
    payslips: &[Payslip],
    (wage_type, language): (WageType, FileLanguage),
    transfer: Option<Uuid>,
) -> Result<(Vec<(Uuid, WpsRow)>, Vec<WpsSkipped>), AppError> {
    let left_out = not_to_send(tx, run.id, transfer).await?;
    let ids: Vec<Uuid> = payslips.iter().map(|p| p.employee_id).collect();
    let bank = people::payroll::bank_details(tx, module.keyring.as_deref(), &ids).await?;
    let names: HashMap<Uuid, (String, String)> = people::payroll::row_facts(tx, &ids)
        .await?
        .into_iter()
        .map(|facts| (facts.employee_id, (facts.full_name_ar, facts.full_name_en)))
        .collect();
    let words = description(language, wage_type, &run.month);
    let mut rows = Vec::new();
    let mut skipped = Vec::new();
    for payslip in payslips {
        let details = bank.get(&payslip.employee_id);
        let parts = split(payslip, wage_type);
        let destination = details.map_or(SalaryDestination::BankAccountKsa, |d| d.destination);
        let account = details.and_then(|d| d.account.as_ref());
        let id_number = details.and_then(|d| d.id_number.clone());
        let reason = left_out
            .get(&payslip.employee_id)
            .copied()
            .or_else(|| {
                skip_reasons(
                    payslip.net_amount,
                    destination,
                    account.is_some(),
                    id_number.is_some(),
                )
                .first()
                .copied()
            })
            .or_else(|| {
                (parts.net() != payslip.net_amount.halalas()).then_some(SkipReason::SplitMismatch)
            });
        match (reason, account, id_number) {
            (None, Some(account), Some(id_number)) => {
                let (account, bank) = account_fields(account);
                let (name_ar, name_en) =
                    names.get(&payslip.employee_id).cloned().unwrap_or_default();
                rows.push((
                    payslip.employee_id,
                    WpsRow {
                        account,
                        name: match language {
                            FileLanguage::Ar => name_ar,
                            FileLanguage::En => name_en,
                        },
                        bank,
                        description: words.clone(),
                        split: parts,
                        id_number,
                    },
                ));
            }
            (reason, _, _) => skipped.push(WpsSkipped {
                employee_id: payslip.employee_id,
                employee_code: payslip.employee_code.clone(),
                reason: reason.unwrap_or(SkipReason::MissingAccount),
            }),
        }
    }
    Ok((rows, skipped))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calc::{LineUnit, PayLine};
    use crate::payslips::PayslipFacts;

    #[test]
    fn a_file_made_again_keeps_its_day_and_another_one_is_asked_for() {
        let date = |day| NaiveDate::from_ymd_opt(2026, 11, day).unwrap();
        let today = date(20);
        let ask = |day: Option<u32>, kind, acknowledge_bank_file| WpsFileInput {
            value_date: day.map(|day| CivilDate::from_naive(date(day))),
            wage_type: kind,
            acknowledge_bank_file,
            ..WpsFileInput::default()
        };
        let told = |input: &WpsFileInput, before| {
            day_and_kind(input, today, before).map_err(|error| error.details[0].code.clone())
        };
        let (wages, settlements) = (WageType::Wages, WageType::Settlements);
        let made = |day, kind| {
            Some(FileBefore {
                of: Some((date(day), kind)),
            })
        };
        let past = Err("IN_THE_PAST".to_owned());
        let exported = Err("BANK_FILE_EXPORTED".to_owned());
        // The first file.
        assert_eq!(told(&ask(None, None, false), None), Ok((today, wages)));
        assert_eq!(told(&ask(Some(19), None, false), None), past);
        // The same one again, also when its day is over.
        let same = Ok((date(18), settlements));
        assert_eq!(told(&ask(None, None, false), made(18, settlements)), same);
        assert_eq!(
            told(&ask(Some(18), None, false), made(18, settlements)),
            same
        );
        // Another day, another kind.
        assert_eq!(told(&ask(Some(20), None, false), made(18, wages)), exported);
        assert_eq!(
            told(&ask(None, Some(settlements), false), made(21, wages)),
            exported
        );
        let other = ask(Some(21), None, true);
        assert_eq!(told(&other, made(18, wages)), Ok((date(21), wages)));
        assert_eq!(told(&ask(Some(19), None, true), made(18, wages)), past);
        // Nobody knows the day of the file before.
        let unknown = Some(FileBefore { of: None });
        assert_eq!(told(&ask(None, None, false), unknown), exported);
        assert_eq!(told(&ask(None, None, true), unknown), Ok((today, wages)));
    }

    #[test]
    fn amounts_are_formatted_from_halalas() {
        assert_eq!(sar(0), "0.00");
        assert_eq!(sar(5), "0.05");
        assert_eq!(sar(123_456), "1234.56");
        assert_eq!(sar(-150), "-1.50");
    }

    fn row(account: &str, bank: &str, split: Split, id_number: &str) -> WpsRow {
        WpsRow {
            account: account.to_owned(),
            name: "Synthetic\tEmployee".to_owned(),
            bank: bank.to_owned(),
            description: "Salary 2026-11".to_owned(),
            split,
            id_number: id_number.to_owned(),
        }
    }

    #[test]
    fn the_file_has_a_header_group_and_one_content_row_per_employee() {
        let header = WpsHeader {
            payroll_bank: "RJHI".to_owned(),
            bank_establishment_id: "EST0001".to_owned(),
            establishment_account: String::new(),
            value_date: NaiveDate::from_ymd_opt(2026, 12, 2).unwrap(),
            reference: "0123456789ABCDEF".to_owned(),
            mhrsd_establishment_no: "10-123456".to_owned(),
        };
        let rows = vec![
            row(
                "SA0380000000608010167519",
                "",
                Split {
                    basic: 1_000_000,
                    housing: 250_000,
                    other: 15_050,
                    deductions: 97_500,
                },
                "1000000001",
            ),
            row(
                "GB82WEST12345698765432",
                "WESTGB2L",
                Split {
                    basic: 400_000,
                    housing: 0,
                    other: 0,
                    deductions: 0,
                },
                "2000000002",
            ),
        ];
        let text = render(&header, &rows);
        let lines: Vec<&str> = text.split("\r\n").collect();
        assert_eq!(
            lines,
            vec![
                "[DEST-ID]\t[ESTB-ID]\t[BANK-ACC]\t[32A-CCY]\t[32A-VAL]\t[32A-AMT]\t[D-DATE]\t[FILE-REF]\t[FILE-REJCDE]\t[MOL-ESTBID]",
                "RJHI\tEST0001\t\tSAR\t20261202\t15675.50\t\t0123456789ABCDEF\t\t10-123456",
                "[32B-AMT]\t[59-ACC]\t[59-NAME]\t[57-BANK]\t[70-DET]\t[RET-CODE]\t[MOL-BAS]\t[MOL-HAL]\t[MOL-OEA]\t[MOL-DED]\t[MOL-ID]\t[TRN-REF]\t[TRN-STATUS]\t[TRN-DATE]",
                "11675.50\tSA0380000000608010167519\tSynthetic Employee\t\tSalary 2026-11\t\t10000.00\t2500.00\t150.50\t975.00\t1000000001\t\t\t",
                "4000.00\tGB82WEST12345698765432\tSynthetic Employee\tWESTGB2L\tSalary 2026-11\t\t4000.00\t0.00\t0.00\t0.00\t2000000002\t\t\t",
                "",
            ]
        );
        // The header total is the sum of the rows, and every row is its own split.
        assert_eq!(sar(rows.iter().map(|r| r.split.net()).sum()), "15675.50");
    }

    fn payslip(lines: Vec<PayLine>, net: i64) -> Payslip {
        Payslip {
            work_days: crate::work_days::work_days(30, 30, true, &[], None, Default::default()),
            id: Uuid::nil(),
            run_id: Uuid::nil(),
            employee_id: Uuid::nil(),
            employee_code: "E1".to_owned(),
            gosi_regime: None,
            days_in_period: 30,
            employed_days: 30,
            gross_amount: Money::from_halalas(0),
            deduction_amount: Money::from_halalas(0),
            net_amount: Money::from_halalas(net),
            employer_contribution: Money::from_halalas(0),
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
                carried_forward: vec![],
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
            warnings: vec![],
            component_names: vec![],
            payment: None,
            held_amount: None,
            social_insurance: None,
        }
    }

    fn line(code: &str, kind: LineKind, amount: i64) -> PayLine {
        PayLine {
            code: code.to_owned(),
            kind,
            amount,
            quantity: None,
            quantity_x100: None,
            unit: Some(LineUnit::Days),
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

    #[test]
    fn basic_housing_other_earnings_and_deductions_make_the_net() {
        let slip = payslip(
            vec![
                line("BASIC", LineKind::Earning, 1_000_000),
                line("HOUSING", LineKind::Earning, 250_000),
                line("TRANSPORT", LineKind::Earning, 50_000),
                line("OVERTIME", LineKind::Earning, 10_000),
                line("GOSI_EMPLOYEE", LineKind::Deduction, 121_875),
                line("ABSENCE", LineKind::Deduction, 33_333),
                line("GOSI_EMPLOYER", LineKind::Employer, 146_875),
            ],
            1_154_792,
        );
        let wages = split(&slip, WageType::Wages);
        assert_eq!(
            wages,
            Split {
                basic: 1_000_000,
                housing: 250_000,
                other: 60_000,
                deductions: 155_208,
            }
        );
        assert_eq!(wages.net(), slip.net_amount.halalas());
        // Settlements carry no basic wage: it moves to other earnings, the net stays.
        let settlements = split(&slip, WageType::Settlements);
        assert_eq!((settlements.basic, settlements.other), (0, 1_060_000));
        assert_eq!(settlements.net(), wages.net());
    }

    /// T-0278 S7: the bank file carries what is paid of the basic salary and of housing, not the full month's pay.
    #[test]
    fn the_days_before_joining_are_taken_off_the_wage_they_belong_to() {
        use crate::calc::{JoinerDifference, joiner_lines};
        let parts =
            |difference, wage_type| split(&payslip(joiner_lines(difference), 686_129), wage_type);
        for wage_type in [WageType::Wages, WageType::Settlements] {
            let own = parts(JoinerDifference::OwnLines, wage_type);
            assert_eq!(own, parts(JoinerDifference::InPay, wage_type));
            assert_eq!(own.net(), 686_129);
        }
        assert_eq!(
            parts(JoinerDifference::OwnLines, WageType::Wages),
            Split {
                basic: 516_129,
                housing: 129_032,
                other: 30_968 + 10_000,
                deductions: 0,
            }
        );
    }

    /// T-0280 S7: the bank file carries the basic salary and the housing with the days of annual leave.
    #[test]
    fn the_days_of_annual_leave_stay_in_the_wage_they_belong_to() {
        use crate::calc::{PaidLeaveDifference, leave_lines};
        let parts = |difference| {
            split(
                &payslip(leave_lines(difference), 1_320_000),
                WageType::Wages,
            )
        };
        assert_eq!(
            parts(PaidLeaveDifference::OwnLines),
            Split {
                basic: 1_000_000,
                housing: 250_000,
                other: 60_000 + 10_000,
                deductions: 0,
            }
        );
        assert_eq!(
            parts(PaidLeaveDifference::OwnLines),
            parts(PaidLeaveDifference::InPay)
        );
    }

    #[test]
    fn people_outside_the_bank_file_are_named_with_a_reason() {
        use SalaryDestination::*;
        let pay = Money::from_halalas(100);
        assert!(skip_reasons(pay, BankAccountKsa, true, true).is_empty());
        assert!(skip_reasons(pay, PayrollCard, true, true).is_empty());
        assert!(skip_reasons(pay, ForeignBankAccount, true, true).is_empty());
        assert_eq!(
            skip_reasons(pay, BankAccountKsa, false, true),
            [SkipReason::NoIban]
        );
        assert_eq!(
            skip_reasons(pay, PayrollCard, false, true),
            [SkipReason::MissingAccount]
        );
        assert_eq!(
            skip_reasons(pay, ForeignBankAccount, false, false),
            [SkipReason::MissingAccount, SkipReason::NoIdNumber]
        );
        // Cash is never in the file, even with an account on record.
        assert_eq!(skip_reasons(pay, Cash, true, true), [SkipReason::Cash]);
        assert_eq!(
            skip_reasons(Money::from_halalas(0), BankAccountKsa, true, true),
            [SkipReason::NetNotPositive]
        );
    }

    #[test]
    fn text_values_never_break_the_columns() {
        assert_eq!(field("a\tb\r\nc", 140), "a b  c");
        assert_eq!(field(&"x".repeat(200), 140).chars().count(), 140);
        assert_eq!(
            account_fields(&PayAccount::Foreign {
                account: "000123".into(),
                bic: None,
                bank_name: Some("Synthetic Bank".into()),
            }),
            ("000123".to_owned(), "Synthetic Bank".to_owned())
        );
    }

    #[test]
    fn the_description_follows_the_language_and_the_wage_type() {
        assert_eq!(
            description(FileLanguage::En, WageType::Wages, "2026-11"),
            "Salary 2026-11"
        );
        assert_eq!(
            description(FileLanguage::Ar, WageType::Settlements, "2026-11"),
            "مستحقات 2026-11"
        );
    }
}
