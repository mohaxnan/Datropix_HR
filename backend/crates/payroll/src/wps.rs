//! The bank transfer file of a run in the WPS "Salary Information File" layout (card T-0121 D10):
//! one `EDR` record per paid employee and one closing `SCR` control record, comma separated,
//! amounts in SAR with two decimals (formatted from integer halalas, never through a float).
//!
//! EXPORT ONLY: the file is returned to the caller (who uploads it to the bank / Mudad himself);
//! the system never sends it anywhere. Only a LOCKED run can be exported, because the amounts may change
//! before, and whoever is recorded as paid is left out, so no second payday pays him again (T-0150). The file
//! carries IBANs and identity numbers: it is never logged or stored, and the audit row holds counts
//! only. The exact column layout differs between banks: VERIFY against the payroll bank's
//! specification before production use.
//!
//! ```text
//! EDR,<id number>,<bank code>,<IBAN>,<period start>,<period end>,<days>,<fixed>,<variable>,<leave days>
//! SCR,<establishment no>,<bank SARIE id>,<file date>,<HHMM>,<MMYYYY>,<records>,<total>,SAR,<run ref>
//! ```
//! fixed = net pay without the variable part; variable = overtime + one-off additions (capped at net).

use std::collections::BTreeSet;

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{Duration, NaiveDate, NaiveDateTime};
use kernel::{AppError, Money};
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::calc::{LineKind, LineUnit};
use crate::payments::not_to_send;
use crate::payslips::{Payslip, payslips_of};
use crate::runs::{RunStatus, lock_status};
use crate::{Payroll, RUN_EXPORT, conflict, field_error, invalid, query_failed};

pub const WPS_EXPORTED: Action = Action::new("payroll.run.export_wps");

/// Why an employee is left out of the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SkipReason {
    /// Net pay is zero or negative.
    NetNotPositive,
    NoIban,
    NoIdNumber,
    /// His payment is already recorded (T-0150).
    AlreadyPaid,
    /// His salary goes with a later one that is not locked yet. Once it is, this month's file has him again (T-0150).
    WithLaterSalary,
}

/// Whom the bank file is for.
#[derive(Debug, Clone, Default, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct WpsFileInput {
    /// Employees of the run; omit for everyone. 400 `employee_ids` REQUIRED (an empty list);
    /// `employee_ids[n]` NOT_IN_RUN.
    pub employee_ids: Option<Vec<Uuid>>,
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

/// The generated file (personal data: IBANs + identity numbers).
#[derive(Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct WpsFile {
    /// e.g. `WPS_<establishment>_2026-11.csv`.
    pub file_name: String,
    /// `text/csv`.
    pub content_type: String,
    /// The file text (CRLF line ends).
    pub content: String,
    /// EDR records in the file.
    pub record_count: i32,
    /// Sum of the EDR amounts (halalas).
    pub total_amount: Money,
    /// Employees left out of the file.
    pub skipped: Vec<WpsSkipped>,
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

/// One EDR record before formatting.
#[derive(Clone, PartialEq, Eq)]
pub struct EdrRecord {
    pub id_number: String,
    pub iban: String,
    pub days: i32,
    pub fixed: i64,
    pub variable: i64,
    pub leave_days: i64,
}

/// The SCR header values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScrHeader {
    pub establishment_no: String,
    pub bank_code: String,
    /// Local Saudi date and time of the file.
    pub created_at: NaiveDateTime,
    pub period_start: NaiveDate,
    pub period_end: NaiveDate,
    pub reference: String,
}

/// SAR with two decimals from halalas (`123456` → `1234.56`).
pub fn sar(halalas: i64) -> String {
    let sign = if halalas < 0 { "-" } else { "" };
    let abs = halalas.unsigned_abs();
    format!("{sign}{}.{:02}", abs / 100, abs % 100)
}

/// The bank code of a Saudi IBAN (characters 5–6, `SAkk BB…`).
pub fn bank_code(iban: &str) -> &str {
    iban.get(4..6).unwrap_or("")
}

/// Renders the file (EDR records, then the SCR record), CRLF line ends.
pub fn render(header: &ScrHeader, records: &[EdrRecord]) -> Result<String, AppError> {
    let mut writer = csv::WriterBuilder::new()
        .terminator(csv::Terminator::CRLF)
        .flexible(true)
        .from_writer(Vec::new());
    let failed = |_| {
        tracing::error!("wps file could not be written");
        AppError::internal()
    };
    let start = header.period_start.format("%Y-%m-%d").to_string();
    let end = header.period_end.format("%Y-%m-%d").to_string();
    let mut total = 0i64;
    for record in records {
        total += record.fixed + record.variable;
        writer
            .write_record([
                "EDR",
                record.id_number.as_str(),
                bank_code(&record.iban),
                record.iban.as_str(),
                start.as_str(),
                end.as_str(),
                record.days.to_string().as_str(),
                sar(record.fixed).as_str(),
                sar(record.variable).as_str(),
                record.leave_days.to_string().as_str(),
            ])
            .map_err(failed)?;
    }
    writer
        .write_record([
            "SCR",
            header.establishment_no.as_str(),
            header.bank_code.as_str(),
            header.created_at.format("%Y-%m-%d").to_string().as_str(),
            header.created_at.format("%H%M").to_string().as_str(),
            header.period_start.format("%m%Y").to_string().as_str(),
            records.len().to_string().as_str(),
            sar(total).as_str(),
            "SAR",
            header.reference.as_str(),
        ])
        .map_err(failed)?;
    let bytes = writer.into_inner().map_err(|_| AppError::internal())?;
    String::from_utf8(bytes).map_err(|_| AppError::internal())
}

/// Why the bank file leaves a person out who is not paid yet, the reason it names first; empty = he is in
/// it. The check before the month ([`crate::month`]) asks the same.
pub(crate) fn skip_reasons(net: Money, has_iban: bool, has_id_number: bool) -> Vec<SkipReason> {
    [
        (net.halalas() <= 0, SkipReason::NetNotPositive),
        (!has_iban, SkipReason::NoIban),
        (!has_id_number, SkipReason::NoIdNumber),
    ]
    .into_iter()
    .filter_map(|(skips, reason)| skips.then_some(reason))
    .collect()
}

/// (fixed, variable) of a payslip's net pay.
fn split(payslip: &Payslip) -> (i64, i64) {
    let net = payslip.net_amount.halalas().max(0);
    let variable: i64 = payslip
        .lines
        .iter()
        // Fixed components are counted in days; overtime (minutes) and one-off additions are not.
        .filter(|l| l.kind == LineKind::Earning && l.unit != Some(LineUnit::Days))
        .map(|l| l.amount)
        .sum::<i64>()
        .min(net);
    (net - variable, variable)
}

/// Needs `payroll.run.export`. 404 unknown run; 409 RUN_NOT_LOCKED unless LOCKED. Audited (counts
/// only). Recurring components count as fixed pay.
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
    caller.require(&mut tx, RUN_EXPORT).await?;
    // Row-locked: a reopening (T-0244 S2) waits for the export, or the export finds the run open.
    let run = lock_status(&mut tx, run_id).await?;
    if run.status != RunStatus::Locked {
        return Err(conflict(
            "The bank file is made after the payroll run is locked.",
            "status",
            "RUN_NOT_LOCKED",
        ));
    }
    let entity = tenancy::legal_entities::payroll_header(&mut tx, run.legal_entity_id)
        .await?
        .ok_or_else(AppError::internal)?;
    let payslips = payslips_of(&mut tx, run_id, None).await?;
    let payslips = choose(payslips, input.employee_ids.as_deref())?;
    let left_out = not_to_send(&mut tx, run_id).await?;
    let ids: Vec<Uuid> = payslips.iter().map(|p| p.employee_id).collect();
    let bank = people::payroll::bank_details(&mut tx, module.keyring.as_deref(), &ids).await?;
    let mut records = Vec::new();
    let mut skipped = Vec::new();
    for payslip in &payslips {
        let details = bank.get(&payslip.employee_id);
        let iban = details.and_then(|d| d.iban.clone());
        let id_number = details.and_then(|d| d.id_number.clone());
        let reason = left_out.get(&payslip.employee_id).copied().or_else(|| {
            skip_reasons(payslip.net_amount, iban.is_some(), id_number.is_some())
                .first()
                .copied()
        });
        match (reason, iban, id_number) {
            (None, Some(iban), Some(id_number)) => {
                let (fixed, variable) = split(payslip);
                records.push(EdrRecord {
                    id_number,
                    iban,
                    days: payslip.employed_days,
                    fixed,
                    variable,
                    leave_days: payslip.facts.unpaid_leave_days,
                });
            }
            (reason, _, _) => skipped.push(WpsSkipped {
                employee_id: payslip.employee_id,
                employee_code: payslip.employee_code.clone(),
                reason: reason.unwrap_or(SkipReason::NoIban),
            }),
        }
    }
    let establishment = entity
        .mhrsd_establishment_no
        .clone()
        .unwrap_or_else(|| "UNKNOWN".to_owned());
    let header = ScrHeader {
        establishment_no: establishment.clone(),
        bank_code: entity.payroll_bank_sarie_id.clone().unwrap_or_default(),
        // Saudi Arabia is UTC+03:00 all year (no DST).
        created_at: (module.attendance.now() + Duration::hours(3)).naive_utc(),
        period_start: run.period_start.as_naive(),
        period_end: run.period_end.as_naive(),
        reference: run.id.simple().to_string(),
    };
    let content = render(&header, &records)?;
    let total: i64 = records.iter().map(|r| r.fixed + r.variable).sum();
    let record_count = i32::try_from(records.len()).unwrap_or(i32::MAX);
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
                "record_count": record_count, "total_amount": total, "skipped": skipped.len(),
            })),
        },
    )
    .await?;
    // A reopening after this export must say so (T-0244 S2, d776-5).
    sqlx::query("UPDATE payroll_runs SET wps_exported_at = now() WHERE tenant_id = $1 AND id = $2")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(run_id)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("record the bank file export"))?;
    tx.commit().await?;
    let file_name = format!(
        "WPS_{}_{}.csv",
        establishment.replace(|c: char| !c.is_ascii_alphanumeric() && c != '-', ""),
        run.month
    );
    Ok(WpsFile {
        file_name,
        content_type: "text/csv".to_owned(),
        content,
        record_count,
        total_amount: Money::from_halalas(total),
        skipped,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calc::PayLine;
    use crate::payslips::PayslipFacts;

    #[test]
    fn amounts_are_formatted_from_halalas() {
        assert_eq!(sar(0), "0.00");
        assert_eq!(sar(5), "0.05");
        assert_eq!(sar(123_456), "1234.56");
        assert_eq!(sar(-150), "-1.50");
    }

    #[test]
    fn the_bank_code_comes_from_the_iban() {
        assert_eq!(bank_code("SA0380000000608010167519"), "80");
        assert_eq!(bank_code("SA"), "");
    }

    #[test]
    fn the_file_has_one_edr_per_employee_and_a_closing_scr() {
        let header = ScrHeader {
            establishment_no: "1-12345".to_owned(),
            bank_code: "RJHISARI".to_owned(),
            created_at: NaiveDate::from_ymd_opt(2026, 12, 2)
                .unwrap()
                .and_hms_opt(9, 5, 0)
                .unwrap(),
            period_start: NaiveDate::from_ymd_opt(2026, 11, 1).unwrap(),
            period_end: NaiveDate::from_ymd_opt(2026, 11, 30).unwrap(),
            reference: "run1".to_owned(),
        };
        let records = vec![
            EdrRecord {
                id_number: "1000000001".to_owned(),
                iban: "SA0380000000608010167519".to_owned(),
                days: 30,
                fixed: 1_000_000,
                variable: 15_050,
                leave_days: 0,
            },
            EdrRecord {
                id_number: "2000000002".to_owned(),
                iban: "SA4420000001234567891234".to_owned(),
                days: 12,
                fixed: 400_000,
                variable: 0,
                leave_days: 2,
            },
        ];
        let text = render(&header, &records).unwrap();
        let lines: Vec<&str> = text.split("\r\n").collect();
        assert_eq!(
            lines,
            vec![
                "EDR,1000000001,80,SA0380000000608010167519,2026-11-01,2026-11-30,30,10000.00,150.50,0",
                "EDR,2000000002,20,SA4420000001234567891234,2026-11-01,2026-11-30,12,4000.00,0.00,2",
                "SCR,1-12345,RJHISARI,2026-12-02,0905,112026,2,14150.50,SAR,run1",
                "",
            ]
        );
    }

    #[test]
    fn overtime_and_additions_are_the_variable_part() {
        let line = |code: &str, amount: i64, unit: Option<crate::calc::LineUnit>| PayLine {
            code: code.to_owned(),
            kind: LineKind::Earning,
            amount,
            quantity: None,
            unit,
            rate_bp: None,
            name_ar: None,
            name_en: None,
            overtime: None,
            correction: None,
        };
        let days = Some(crate::calc::LineUnit::Days);
        let minutes = Some(crate::calc::LineUnit::Minutes);
        let payslip = Payslip {
            work_days: crate::work_days::work_days(30, 30, true, &[], None),
            id: Uuid::nil(),
            run_id: Uuid::nil(),
            employee_id: Uuid::nil(),
            employee_code: "E1".to_owned(),
            gosi_regime: None,
            days_in_period: 30,
            employed_days: 30,
            gross_amount: Money::from_halalas(1_160_000),
            deduction_amount: Money::from_halalas(100_000),
            net_amount: Money::from_halalas(1_060_000),
            employer_contribution: Money::from_halalas(0),
            lines: vec![
                line("BASIC", 1_000_000, days),
                line("TRANSPORT", 50_000, days),
                line("OVERTIME", 10_000, minutes),
                line("BONUS", 100_000, None),
            ],
            facts: PayslipFacts {
                employment: None,
                attendance: None,
                deduction_limit: None,
                absent_days: 0,
                late_minutes: 0,
                unpaid_leave_days: 0,
                early_leave_minutes: 0,
                short_minutes: 0,
                missing_punch_days: 0,
                overtime_minutes: 60,
                attendance_computed_to: None,
                carried_forward: vec![],
            },
            warnings: vec![],
            component_names: vec![],
            payment: None,
        };
        assert_eq!(split(&payslip), (950_000, 110_000));
    }
}
