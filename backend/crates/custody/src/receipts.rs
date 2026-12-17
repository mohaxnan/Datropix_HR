//! Printed custody papers (card T-0154 B2, spec 13 §14, §15, §17), Arabic or English, rendered on
//! demand by the `documents` crate with `custody.typ`; nothing is stored:
//!
//! - the hand-over receipt: the item, its accessories, the undertaking and the confirmation;
//! - the return receipt: the condition it came back in and what is missing;
//! - the clearance of an employee who holds nothing any more.
//!
//! Needs `custody.assignment.read` on the employee (he prints his own). Audited. Notes and dispute
//! texts are never printed; the QR code holds the random id of the record only.

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::NaiveDate;
use db::TenantTx;
use kernel::AppError;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::assignments::{
    AcknowledgedVia, Assignment, AssignmentStatus, Condition, CustodySettledAs, CustodyStage,
    all_of, read,
};
use crate::types::{self, AssetNumberKind};
use crate::{ASSIGNMENT_READ, Custody, conflict, damage, query_failed, require_on_employee};

/// The layout (Typst source, part of the code).
pub const LAYOUT: &str = include_str!("custody.typ");
pub const RECEIPT_DOWNLOADED: Action = Action::new("custody.assignment.receipt");
pub const CLEARANCE_DOWNLOADED: Action = Action::new("custody.clearance.print");
/// The columns of the clearance table.
const CLEARANCE_COLUMNS: usize = 5;

/// The language of a printed custody paper.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CustodyPrintLanguage {
    #[default]
    Ar,
    En,
}

impl CustodyPrintLanguage {
    fn pick(self, ar: &str, en: &str) -> String {
        match self {
            CustodyPrintLanguage::Ar => ar.to_owned(),
            CustodyPrintLanguage::En => en.to_owned(),
        }
    }

    /// A list of names as one line.
    fn join(self, names: &[String]) -> String {
        names.join(match self {
            CustodyPrintLanguage::Ar => "، ",
            CustodyPrintLanguage::En => ", ",
        })
    }
}

/// Which receipt of an assignment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CustodyReceiptKind {
    /// What the employee received.
    #[default]
    Handover,
    /// What he gave back.
    Return,
}

/// A rendered paper.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustodyPdf {
    pub file_name: String,
    pub bytes: Vec<u8>,
}

/// Who the paper is about (pure input of the layouts).
#[derive(Debug, Clone, Default)]
pub struct Party {
    pub company: String,
    pub employee_name: String,
    pub employee_code: String,
}

/// The wording of the undertaking to print on a hand-over receipt.
#[derive(Debug, Clone, Default)]
pub struct UndertakingText {
    pub ar: String,
    pub en: String,
}

fn condition_label(condition: Condition, language: CustodyPrintLanguage) -> String {
    let (ar, en) = match condition {
        Condition::New => ("جديدة", "New"),
        Condition::Good => ("جيدة", "Good"),
        Condition::Fair => ("مقبولة", "Fair"),
        Condition::Poor => ("رديئة", "Poor"),
        Condition::Damaged => ("تالفة", "Damaged"),
        Condition::Lost => ("مفقودة", "Lost"),
    };
    language.pick(ar, en)
}

fn number_label(kind: AssetNumberKind, language: CustodyPrintLanguage) -> String {
    let (ar, en) = match kind {
        AssetNumberKind::Serial | AssetNumberKind::None => ("الرقم التسلسلي", "Serial no."),
        AssetNumberKind::Plate => ("رقم اللوحة", "Plate no."),
        AssetNumberKind::Imei => ("رقم IMEI", "IMEI"),
        AssetNumberKind::CardNumber => ("رقم البطاقة", "Card no."),
    };
    language.pick(ar, en)
}

fn item_label(assignment: &Assignment, language: CustodyPrintLanguage) -> String {
    match &assignment.custody_type {
        Some(kind) => format!(
            "{} ({})",
            assignment.asset_name,
            language.pick(&kind.name_ar, &kind.name_en)
        ),
        None => assignment.asset_name.clone(),
    }
}

fn party_facts(party: &Party, language: CustodyPrintLanguage) -> Vec<Value> {
    vec![
        json!([language.pick("الموظف", "Employee"), party.employee_name]),
        json!([
            language.pick("الرقم الوظيفي", "Employee no."),
            party.employee_code
        ]),
    ]
}

fn paper(
    language: CustodyPrintLanguage,
    title: String,
    party: &Party,
    facts: Vec<Value>,
    paragraphs: Vec<String>,
    reference: Uuid,
    issued_on: NaiveDate,
) -> Result<Value, AppError> {
    let qr = documents::qr_svg(&reference.to_string()).map_err(|_| AppError::internal())?;
    Ok(json!({
        "lang": language.pick("ar", "en"),
        "title": title,
        "company": party.company,
        "facts": facts,
        "headers": [],
        "rows": [],
        "paragraphs": paragraphs,
        "signatures": [
            language.pick("توقيع الموظف", "Employee's signature"),
            language.pick("توقيع مسؤول العهد", "Custody officer's signature"),
        ],
        "signature_hint": language.pick("الاسم والتاريخ", "Name and date"),
        "reference": format!("{}: {reference}", language.pick("المرجع", "Reference")),
        "footer": format!(
            "{} {}",
            language.pick("مستند صادر من النظام بتاريخ", "System-generated document, issued on"),
            documents::format_date(issued_on)
        ),
        "qr": qr,
    }))
}

/// The layout inputs of a receipt. `undertaking` = the wording he accepted, or the one in force
/// while he has not confirmed yet; `None` prints none (confirmed without one).
pub fn receipt_inputs(
    assignment: &Assignment,
    kind: CustodyReceiptKind,
    undertaking: Option<&UndertakingText>,
    party: &Party,
    language: CustodyPrintLanguage,
    today: NaiveDate,
) -> Result<Value, AppError> {
    let mut facts = party_facts(party, language);
    facts.push(json!([
        language.pick("العهدة", "Item"),
        item_label(assignment, language)
    ]));
    facts.push(json!([
        language.pick("رمز الأصل", "Asset code"),
        assignment.asset_code
    ]));
    if let Some(number) = &assignment.serial_number {
        let number_kind = assignment
            .custody_type
            .as_ref()
            .map_or(AssetNumberKind::Serial, |t| t.number_kind);
        facts.push(json!([number_label(number_kind, language), number]));
    }
    facts.push(json!([
        language.pick("تاريخ التسليم", "Handed over on"),
        documents::format_date(assignment.assigned_on.as_naive())
    ]));
    facts.push(json!([
        language.pick("الحالة عند التسليم", "Condition at hand-over"),
        condition_label(assignment.condition_out, language)
    ]));
    if !assignment.accessories.is_empty() {
        facts.push(json!([
            language.pick("الملحقات", "Accessories"),
            language.join(&assignment.accessories)
        ]));
    }
    let mut paragraphs = Vec::new();
    let title = match kind {
        CustodyReceiptKind::Handover => {
            if let Some(expected) = assignment.expected_return_on {
                facts.push(json!([
                    language.pick("تاريخ الإعادة المتوقع", "Expected return"),
                    documents::format_date(expected.as_naive())
                ]));
            }
            if let Some(text) = undertaking {
                paragraphs.push(language.pick(&text.ar, &text.en));
            }
            paragraphs.push(confirmation(assignment, language));
            language.pick("إيصال تسليم عهدة", "Custody hand-over receipt")
        }
        CustodyReceiptKind::Return => {
            if let Some(returned) = assignment.returned_on {
                facts.push(json!([
                    language.pick("تاريخ الإعادة", "Returned on"),
                    documents::format_date(returned.as_naive())
                ]));
            }
            if let Some(condition) = assignment.condition_in {
                facts.push(json!([
                    language.pick("الحالة عند الإعادة", "Condition on return"),
                    condition_label(condition, language)
                ]));
            }
            if !assignment.accessories_missing.is_empty() {
                facts.push(json!([
                    language.pick("ملحقات لم تُعَد", "Accessories not returned"),
                    language.join(&assignment.accessories_missing)
                ]));
            }
            paragraphs.push(language.pick(
                "استلمت الشركة العهدة المذكورة أعلاه من الموظف في التاريخ والحالة الموضحين.",
                "The company received the item above from the employee on the date and in the condition shown.",
            ));
            language.pick("إيصال إعادة عهدة", "Custody return receipt")
        }
    };
    paper(
        language,
        title,
        party,
        facts,
        paragraphs,
        assignment.id,
        today,
    )
}

/// How the receipt was confirmed: never claims more than what is recorded.
fn confirmation(assignment: &Assignment, language: CustodyPrintLanguage) -> String {
    let Some(at) = assignment.acknowledged_at else {
        return language.pick(
            "لم يؤكد الموظف الاستلام في النظام بعد.",
            "The employee has not confirmed the receipt in the system yet.",
        );
    };
    let (ar, en) = match assignment.acknowledged_via {
        Some(AcknowledgedVia::Employee) => (
            "أكّد الموظف الاستلام في النظام بتاريخ",
            "The employee confirmed the receipt in the system on",
        ),
        _ => (
            "سُجّل النموذج الورقي الموقّع من الموظف بتاريخ",
            "The paper form signed by the employee was recorded on",
        ),
    };
    let day = documents::format_date(approvals::saudi_date(at.as_datetime()));
    format!("{} {day}.", language.pick(ar, en))
}

/// How an item ended: the condition it came back in, or what the settlement did with it.
fn outcome_label(assignment: &Assignment, language: CustodyPrintLanguage) -> String {
    match (assignment.settled_as, assignment.condition_in) {
        (Some(CustodySettledAs::Charged), _) => language.pick(
            "لم تُعَد، حُسمت من التسوية",
            "Not returned, charged on the settlement",
        ),
        (Some(CustodySettledAs::Waived), _) => {
            language.pick("لم تُعَد، أُعفي الموظف منها", "Not returned, waived")
        }
        (None, Some(condition)) => condition_label(condition, language),
        (None, None) => String::new(),
    }
}

/// The layout inputs of the clearance: every item he gave back, and those settled at the end of
/// service.
pub fn clearance_inputs(
    employee_id: Uuid,
    returned: &[Assignment],
    party: &Party,
    language: CustodyPrintLanguage,
    today: NaiveDate,
) -> Result<Value, AppError> {
    let rows: Vec<[String; CLEARANCE_COLUMNS]> = returned
        .iter()
        .map(|a| {
            [
                item_label(a, language),
                a.asset_code.clone(),
                documents::format_date(a.assigned_on.as_naive()),
                a.returned_on
                    .or(a.settled_on)
                    .map(|d| documents::format_date(d.as_naive()))
                    .unwrap_or_default(),
                outcome_label(a, language),
            ]
        })
        .collect();
    let mut inputs = paper(
        language,
        language.pick("إخلاء طرف العهد", "Custody clearance"),
        party,
        party_facts(party, language),
        vec![language.pick(
            "لا توجد لدى الموظف عهد مفتوحة في النظام في تاريخ إصدار هذا المستند.",
            "The employee holds no open custody item in the system on the date this document was issued.",
        )],
        employee_id,
        today,
    )?;
    if !rows.is_empty() {
        let headers: [String; CLEARANCE_COLUMNS] = [
            language.pick("العهدة", "Item"),
            language.pick("رمز الأصل", "Asset code"),
            language.pick("التسليم", "Handed over"),
            language.pick("الإعادة أو التسوية", "Returned or settled"),
            language.pick("النتيجة", "Outcome"),
        ];
        inputs["headers"] = json!(headers);
        inputs["rows"] = json!(rows);
    }
    Ok(inputs)
}

async fn party(
    tx: &mut TenantTx,
    employee_id: Uuid,
    language: CustodyPrintLanguage,
    today: NaiveDate,
) -> Result<Party, AppError> {
    let facts = people::letters::letter_facts(tx, employee_id, today)
        .await?
        .ok_or_else(AppError::internal)?;
    let company = tenancy::legal_entities::names(tx)
        .await?
        .into_iter()
        .find(|(id, _, _)| *id == facts.legal_entity_id)
        .map(|(_, ar, en)| language.pick(&ar, &en))
        .unwrap_or_default();
    Ok(Party {
        company,
        employee_name: language.pick(&facts.full_name_ar, &facts.full_name_en),
        employee_code: facts.employee_code,
    })
}

async fn render(inputs: Value) -> Result<Vec<u8>, AppError> {
    tokio::task::spawn_blocking(move || documents::render_pdf(LAYOUT, &inputs))
        .await
        .map_err(|_| AppError::internal())?
        .map_err(|error| {
            // The kind only: never the inputs (personal data).
            tracing::error!(error = %error, "custody paper render failed");
            AppError::internal()
        })
}

/// The hand-over or return receipt of an assignment. 404 unknown; 409 `status` DISPUTED / CANCELLED
/// (hand-over), NOT_RETURNED / LOST (return: a lost item was not given back).
pub async fn receipt(
    module: &Custody,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    assignment_id: Uuid,
    kind: CustodyReceiptKind,
    language: CustodyPrintLanguage,
) -> Result<CustodyPdf, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, ASSIGNMENT_READ).await?;
    types::ensure_seeded(&mut tx).await?;
    let today = module.today();
    let assignment = read(&mut tx, caller, assignment_id, today).await?;
    refuse_receipt(&assignment, kind)?;
    let undertaking = match (kind, assignment.acknowledged, assignment.undertaking_id) {
        (CustodyReceiptKind::Return, _, _) | (CustodyReceiptKind::Handover, true, None) => None,
        (CustodyReceiptKind::Handover, true, accepted @ Some(_)) => {
            types::read_undertaking(&mut tx, accepted).await?
        }
        (CustodyReceiptKind::Handover, false, _) => {
            Some(types::current_undertaking(&mut tx).await?)
        }
    }
    .map(|u| UndertakingText {
        ar: u.text_ar,
        en: u.text_en,
    });
    let party = party(&mut tx, assignment.employee_id, language, today).await?;
    let inputs = receipt_inputs(
        &assignment,
        kind,
        undertaking.as_ref(),
        &party,
        language,
        today,
    )?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: RECEIPT_DOWNLOADED,
            entity_type: "custody_assignment",
            entity_id: Some(assignment_id),
            before: None,
            after: Some(json!({ "kind": kind, "language": language })),
        },
    )
    .await?;
    tx.commit().await?;
    let name = match kind {
        CustodyReceiptKind::Handover => "handover",
        CustodyReceiptKind::Return => "return",
    };
    Ok(CustodyPdf {
        file_name: format!(
            "custody-{name}-{}.pdf",
            &assignment_id.simple().to_string()[..8]
        ),
        bytes: render(inputs).await?,
    })
}

fn refuse_receipt(assignment: &Assignment, kind: CustodyReceiptKind) -> Result<(), AppError> {
    let (message, code) = match kind {
        CustodyReceiptKind::Handover if assignment.stage == CustodyStage::Disputed => (
            "The hand-over is disputed: HR corrects or cancels it first.",
            "DISPUTED",
        ),
        CustodyReceiptKind::Handover if assignment.status == AssignmentStatus::Cancelled => {
            ("The hand-over was cancelled.", "CANCELLED")
        }
        CustodyReceiptKind::Return if assignment.status != AssignmentStatus::Returned => {
            ("The item was not returned.", "NOT_RETURNED")
        }
        CustodyReceiptKind::Return if assignment.condition_in == Some(Condition::Lost) => (
            "The item is recorded as lost: nothing was given back.",
            "LOST",
        ),
        _ => return Ok(()),
    };
    Err(conflict(message, "status", code))
}

/// The printed clearance of an employee who holds nothing: what he gave back, and what was charged or
/// waived on his confirmed settlement. 404 unknown; 409 `outstanding` CUSTODY_OUTSTANDING while an item
/// is still with him, DAMAGE_CASE_OPEN while a damage case waits for a decision, an answer or money.
pub async fn clearance(
    module: &Custody,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
    language: CustodyPrintLanguage,
) -> Result<CustodyPdf, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    require_on_employee(&mut tx, caller, ASSIGNMENT_READ, employee_id).await?;
    let today = module.today();
    let open: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM custody_assignments \
         WHERE tenant_id = $1 AND employee_id = $2 AND status = 'OPEN')",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("check open custody"))?;
    if open {
        return Err(conflict(
            "The employee still holds custody items.",
            "outstanding",
            "CUSTODY_OUTSTANDING",
        ));
    }
    if damage::has_open_case(&mut tx, employee_id).await? {
        return Err(conflict(
            "A damage case of the employee is still open.",
            "outstanding",
            "DAMAGE_CASE_OPEN",
        ));
    }
    types::ensure_seeded(&mut tx).await?;
    let closed = [AssignmentStatus::Returned, AssignmentStatus::Settled];
    let returned = all_of(&mut tx, employee_id, &closed, today).await?;
    let party = party(&mut tx, employee_id, language, today).await?;
    let inputs = clearance_inputs(employee_id, &returned, &party, language, today)?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: CLEARANCE_DOWNLOADED,
            entity_type: "employee",
            entity_id: Some(employee_id),
            before: None,
            after: Some(json!({ "language": language, "returned_items": returned.len() })),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(CustodyPdf {
        file_name: format!(
            "custody-clearance-{}.pdf",
            &employee_id.simple().to_string()[..8]
        ),
        bytes: render(inputs).await?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::{AssetCategory, AssetTypeRef};
    use kernel::{CivilDate, Timestamp};

    fn day(d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, d).unwrap()
    }

    fn assignment() -> Assignment {
        Assignment {
            id: Uuid::from_u128(7),
            asset_id: Uuid::from_u128(8),
            asset_code: "LAP-0042".into(),
            asset_name: "حاسب تجريبي".into(),
            category: AssetCategory::Laptop,
            custody_type: Some(AssetTypeRef {
                id: Uuid::from_u128(9),
                name_ar: "حاسب محمول".into(),
                name_en: "Laptop".into(),
                number_kind: AssetNumberKind::Serial,
            }),
            serial_number: Some("SN-1".into()),
            value: None,
            employee_id: Uuid::from_u128(10),
            assigned_on: CivilDate::from_naive(day(1)),
            condition_out: Condition::Good,
            acknowledged: false,
            acknowledged_at: None,
            acknowledged_via: None,
            status: AssignmentStatus::Open,
            stage: CustodyStage::AwaitingReceipt,
            expected_return_on: Some(CivilDate::from_naive(day(30))),
            overdue: false,
            accessories: vec!["شاحن".into(), "حقيبة".into()],
            accessories_missing: Vec::new(),
            undertaking_required: true,
            undertaking_id: None,
            request_id: None,
            dispute: None,
            settled_as: None,
            settled_on: None,
            damage_case: None,
            returned_on: None,
            condition_in: None,
            note: Some("ملاحظة داخلية".into()),
            return_note: None,
            created_at: Timestamp::from_datetime(chrono::DateTime::UNIX_EPOCH),
        }
    }

    fn party() -> Party {
        Party {
            company: "شركة تجريبية".into(),
            employee_name: "موظف تجريبي".into(),
            employee_code: "E-1".into(),
        }
    }

    #[test]
    fn the_receipts_compile_and_print_no_note() {
        let text = UndertakingText {
            ar: "أتعهّد بالمحافظة على العهدة.".into(),
            en: "I undertake to look after this item.".into(),
        };
        for language in [CustodyPrintLanguage::Ar, CustodyPrintLanguage::En] {
            let inputs = receipt_inputs(
                &assignment(),
                CustodyReceiptKind::Handover,
                Some(&text),
                &party(),
                language,
                day(2),
            )
            .unwrap();
            assert!(!inputs.to_string().contains("ملاحظة داخلية"));
            assert_eq!(inputs["paragraphs"].as_array().unwrap().len(), 2);
            let pdf = documents::render_pdf(LAYOUT, &inputs).unwrap();
            assert!(pdf.starts_with(b"%PDF"));
        }
        let back = Assignment {
            status: AssignmentStatus::Returned,
            stage: CustodyStage::Returned,
            returned_on: Some(CivilDate::from_naive(day(20))),
            condition_in: Some(Condition::Damaged),
            accessories_missing: vec!["حقيبة".into()],
            ..assignment()
        };
        let inputs = receipt_inputs(
            &back,
            CustodyReceiptKind::Return,
            None,
            &party(),
            CustodyPrintLanguage::Ar,
            day(20),
        )
        .unwrap();
        assert!(inputs.to_string().contains("تالفة"));
        assert!(
            documents::render_pdf(LAYOUT, &inputs)
                .unwrap()
                .starts_with(b"%PDF")
        );
    }

    #[test]
    fn the_clearance_compiles_with_and_without_items() {
        let back = Assignment {
            returned_on: Some(CivilDate::from_naive(day(20))),
            condition_in: Some(Condition::Good),
            ..assignment()
        };
        let waived = Assignment {
            settled_as: Some(CustodySettledAs::Waived),
            settled_on: Some(CivilDate::from_naive(day(20))),
            ..assignment()
        };
        assert_eq!(
            outcome_label(&waived, CustodyPrintLanguage::En),
            "Not returned, waived"
        );
        for items in [vec![], vec![back, waived]] {
            let inputs = clearance_inputs(
                Uuid::from_u128(10),
                &items,
                &party(),
                CustodyPrintLanguage::Ar,
                day(21),
            )
            .unwrap();
            assert!(
                documents::render_pdf(LAYOUT, &inputs)
                    .unwrap()
                    .starts_with(b"%PDF")
            );
        }
    }

    #[test]
    fn a_receipt_needs_the_fact_it_states() {
        let code = |a: &Assignment, kind| {
            refuse_receipt(a, kind)
                .err()
                .map(|e| e.details[0].code.clone())
        };
        let open = assignment();
        assert_eq!(code(&open, CustodyReceiptKind::Handover), None);
        assert_eq!(
            code(&open, CustodyReceiptKind::Return).as_deref(),
            Some("NOT_RETURNED")
        );
        let disputed = Assignment {
            stage: CustodyStage::Disputed,
            ..assignment()
        };
        assert_eq!(
            code(&disputed, CustodyReceiptKind::Handover).as_deref(),
            Some("DISPUTED")
        );
        let lost = Assignment {
            status: AssignmentStatus::Returned,
            condition_in: Some(Condition::Lost),
            ..assignment()
        };
        assert_eq!(
            code(&lost, CustodyReceiptKind::Return).as_deref(),
            Some("LOST")
        );
    }
}
