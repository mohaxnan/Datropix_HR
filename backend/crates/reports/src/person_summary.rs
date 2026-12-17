//! The printed summary of one person's file (card T-0210): an A4 PDF (layout `person_summary.typ`) with
//! exactly the parts the reader chose.
//!
//! - It needs the right to the file (`people.employee.read`, whole company); HOME, EMERGENCY and
//!   DEPENDANTS also need `people.personal.read`. A part without its right refuses the whole paper
//!   before anything is read: a paper that silently leaves something out would mislead.
//! - Every part is read through the service of its own screen, so opening private data is audited there
//!   as always. The print itself writes one audit event (who, whom, which parts, language; no value);
//!   without it no file leaves.
//! - Pay and the IBAN stand only in the part PAY, identity numbers only in IDENTITY_NUMBERS.

use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::NaiveDate;
use documents::format_money;
use kernel::{AppError, CivilDate, RecordedDate};
use payroll::payslip_pdf::PayslipLanguage;
use people::Ctx;
use people::contracts::{Contract, ContractType};
use people::dependants::DependantRelationship;
use people::documents::DocumentType;
use people::emergency::EmergencyRelationship;
use people::employees::{Employee, EmployeeStatus, Gender};
use people::home::EmployeeHome;
use people::overview::{OverviewFacts, OverviewName};
use people::qualifications::QualificationLevel;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::handover::isolated;
use crate::{ReportFile, Reports, invalid};

/// The layout (Typst source, part of the code).
pub const LAYOUT: &str = include_str!("person_summary.typ");

/// A printed summary, in the audit log (on the employee).
pub const PERSON_PRINTED: Action = Action::new("people.employee.print");

/// A part of the printed summary. HOME, EMERGENCY and DEPENDANTS need `people.personal.read`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SummaryPart {
    /// Names, nationality, gender, birth date, mobile.
    Personal,
    /// National ID, iqama and passport number.
    IdentityNumbers,
    /// Company, unit, position, manager, work location, dates of service.
    Job,
    /// Work e-mail and phone.
    Contact,
    /// The contracts without pay.
    Contract,
    /// Salary and allowances of the latest contract, and the IBAN.
    Pay,
    /// Identity documents with their dates, without numbers.
    Documents,
    Qualifications,
    Home,
    Emergency,
    Dependants,
}

impl SummaryPart {
    const fn personal(self) -> bool {
        matches!(
            self,
            SummaryPart::Home | SummaryPart::Emergency | SummaryPart::Dependants
        )
    }
}

/// What to print.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PersonSummaryInput {
    /// At least one, each once, in the order of the paper. 400 `parts` REQUIRED or DUPLICATE.
    pub parts: Vec<SummaryPart>,
    /// Default AR.
    pub language: Option<PayslipLanguage>,
}

/// One block of the paper: pairs or a table.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Section {
    title: String,
    pairs: Vec<(String, String)>,
    columns: Vec<String>,
    rows: Vec<Vec<String>>,
}

/// The words of one language.
#[derive(Debug, Clone, Copy)]
struct Words {
    ar: bool,
}

impl Words {
    fn pick(self, ar: &str, en: &str) -> String {
        if self.ar { ar } else { en }.to_owned()
    }

    fn name(self, name: &OverviewName) -> String {
        self.pick(&name.name_ar, &name.name_en)
    }

    /// `YYYY-MM-DD`, and the Hijri date as it was written.
    fn recorded(self, date: &RecordedDate) -> String {
        let day = isolated(date.civil_date().as_naive());
        match date.hijri_as_written() {
            Some(hijri) => format!(
                "{day} ({} {})",
                ltr(&hijri.to_string()),
                self.pick("هـ", "AH")
            ),
            None => day,
        }
    }
}

/// A code or number in a left-to-right isolate, so that Arabic text does not reorder it.
fn ltr(text: &str) -> String {
    format!("\u{2066}{text}\u{2069}")
}

fn day(date: CivilDate) -> String {
    isolated(date.as_naive())
}

/// Collects the filled pairs of a section; an empty value is left out.
struct Pairs(Vec<(String, String)>);

impl Pairs {
    fn add(&mut self, label: String, value: Option<String>) {
        if let Some(value) = value.filter(|value| !value.trim().is_empty()) {
            self.0.push((label, value));
        }
    }
}

/// The summary as a PDF. Rights: see the module docs; 404 for an unknown employee. Audited.
pub async fn pdf(
    reports: &Reports,
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
    input: &PersonSummaryInput,
) -> Result<ReportFile, AppError> {
    check_parts(&input.parts)?;
    let language = input.language.unwrap_or_default();
    let words = Words {
        ar: language == PayslipLanguage::Ar,
    };
    let mut tx = ctx
        .database
        .begin_tenant(&ctx.caller.principal.tenant)
        .await?;
    ctx.caller.require(&mut tx, people::EMPLOYEE_READ).await?;
    if input.parts.iter().any(|part| part.personal()) {
        ctx.caller.require(&mut tx, people::PERSONAL_READ).await?;
    }
    let facts = people::overview::facts(&mut tx, employee_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    let company = tenancy::legal_entities::names(&mut tx)
        .await?
        .into_iter()
        .find(|(id, _, _)| *id == facts.legal_entity_id)
        .map(|(_, ar, en)| words.pick(&ar, &en))
        .ok_or_else(AppError::internal)?;
    tx.commit().await?;

    let employee = people::employees::get(ctx, employee_id).await?;
    let mut sections = Vec::with_capacity(input.parts.len());
    for part in &input.parts {
        let page = Page {
            ctx,
            meta,
            words,
            employee: &employee,
            facts: &facts,
            company: &company,
        };
        sections.push(page.section(*part).await?);
    }
    let inputs = layout_inputs(words, &facts, &company, &sections, reports.today());
    let bytes = tokio::task::spawn_blocking(move || documents::render_pdf(LAYOUT, &inputs))
        .await
        .map_err(|_| AppError::internal())?
        .map_err(|error| {
            // The kind only: never the inputs (personal data).
            tracing::error!(error = %error, "person summary render failed");
            AppError::internal()
        })?;

    let mut tx = ctx
        .database
        .begin_tenant(&ctx.caller.principal.tenant)
        .await?;
    let event = AuditEvent {
        action: PERSON_PRINTED,
        entity_type: "employee",
        entity_id: Some(employee_id),
        before: None,
        after: Some(json!({ "parts": input.parts, "language": language })),
    };
    let actor = Actor::from_principal(&ctx.caller.principal);
    audit::record(&mut tx, &actor, meta, event).await?;
    tx.commit().await?;
    Ok(ReportFile {
        file_name: format!("employee-{}.pdf", employee.employee_code),
        row_count: input.parts.len(),
        bytes,
    })
}

fn check_parts(parts: &[SummaryPart]) -> Result<(), AppError> {
    if parts.is_empty() {
        return Err(invalid("parts", "REQUIRED"));
    }
    if parts
        .iter()
        .enumerate()
        .any(|(index, part)| parts[..index].contains(part))
    {
        return Err(invalid("parts", "DUPLICATE"));
    }
    Ok(())
}

/// What every part needs to write itself.
struct Page<'a> {
    ctx: &'a Ctx<'a>,
    meta: &'a RequestMeta,
    words: Words,
    employee: &'a Employee,
    facts: &'a OverviewFacts,
    company: &'a str,
}

impl Page<'_> {
    async fn section(&self, part: SummaryPart) -> Result<Section, AppError> {
        let (ctx, id) = (self.ctx, self.employee.id);
        Ok(match part {
            SummaryPart::Personal => self.personal(),
            SummaryPart::IdentityNumbers => self.identity_numbers(),
            SummaryPart::Job => self.job(),
            SummaryPart::Contact => {
                let contact = people::contact::get(ctx, id).await?;
                let phone = contact
                    .work_phone
                    .map(|phone| match contact.work_phone_extension {
                        Some(extension) => ltr(&format!("{phone} / {extension}")),
                        None => ltr(&phone),
                    });
                self.pairs(
                    "التواصل في العمل",
                    "Work contact",
                    |pairs, w| {
                        pairs.add(w.pick("بريد العمل", "Work e-mail"), contact.work_email);
                        pairs.add(w.pick("هاتف العمل", "Work phone"), phone);
                    },
                )
            }
            SummaryPart::Contract => {
                let contracts = people::contracts::list(ctx, id).await?.items;
                self.contracts(&contracts)
            }
            SummaryPart::Pay => {
                let contracts = people::contracts::list(ctx, id).await?.items;
                self.pay(contracts.first())
            }
            SummaryPart::Documents => self.documents().await?,
            SummaryPart::Qualifications => self.qualifications().await?,
            SummaryPart::Home => {
                let home = people::home::get(ctx, self.meta, id).await?;
                self.home(&home)
            }
            SummaryPart::Emergency => self.emergency().await?,
            SummaryPart::Dependants => self.dependants().await?,
        })
    }

    fn pairs(&self, ar: &str, en: &str, fill: impl FnOnce(&mut Pairs, Words)) -> Section {
        let mut pairs = Pairs(Vec::new());
        fill(&mut pairs, self.words);
        Section {
            title: self.words.pick(ar, en),
            pairs: pairs.0,
            columns: Vec::new(),
            rows: Vec::new(),
        }
    }

    fn table(
        &self,
        ar: &str,
        en: &str,
        columns: &[(&str, &str)],
        rows: Vec<Vec<String>>,
    ) -> Section {
        Section {
            title: self.words.pick(ar, en),
            pairs: Vec::new(),
            columns: columns
                .iter()
                .map(|(ar, en)| self.words.pick(ar, en))
                .collect(),
            rows,
        }
    }

    fn personal(&self) -> Section {
        let e = self.employee;
        self.pairs(
            "البيانات الشخصية",
            "Personal data",
            |pairs, w| {
                pairs.add(
                    w.pick("الاسم بالعربية", "Name in Arabic"),
                    Some(e.full_name_ar.clone()),
                );
                pairs.add(
                    w.pick("الاسم بالإنجليزية", "Name in English"),
                    Some(e.full_name_en.clone()),
                );
                pairs.add(
                    w.pick("الجنسية", "Nationality"),
                    Some(e.nationality.clone()),
                );
                let gender = match e.gender {
                    Gender::Male => w.pick("ذكر", "Male"),
                    Gender::Female => w.pick("أنثى", "Female"),
                };
                pairs.add(w.pick("الجنس", "Gender"), Some(gender));
                pairs.add(
                    w.pick("تاريخ الميلاد", "Birth date"),
                    e.birth_date.as_ref().map(|date| w.recorded(date)),
                );
                pairs.add(w.pick("الجوال", "Mobile"), e.mobile.as_deref().map(ltr));
            },
        )
    }

    fn identity_numbers(&self) -> Section {
        let e = self.employee;
        self.pairs("أرقام الهوية", "Identity numbers", |pairs, w| {
            pairs.add(
                w.pick("الهوية الوطنية", "National ID"),
                e.national_id.as_deref().map(ltr),
            );
            pairs.add(
                w.pick("الإقامة", "Iqama"),
                e.iqama_number.as_deref().map(ltr),
            );
            pairs.add(
                w.pick("جواز السفر", "Passport"),
                e.passport_number.as_deref().map(ltr),
            );
        })
    }

    fn job(&self) -> Section {
        let f = self.facts;
        self.pairs("الوظيفة", "Job", |pairs, w| {
            pairs.add(
                w.pick(crate::ENTITY_LABEL, "Legal entity"),
                Some(self.company.to_owned()),
            );
            let named = |name: &Option<OverviewName>| name.as_ref().map(|name| w.name(name));
            pairs.add(w.pick("الإدارة", "Department"), named(&f.org_unit));
            pairs.add(w.pick("المسمى الوظيفي", "Position"), named(&f.position));
            pairs.add(
                w.pick("المدير المباشر", "Direct manager"),
                f.manager
                    .as_ref()
                    .map(|manager| w.pick(&manager.full_name_ar, &manager.full_name_en)),
            );
            pairs.add(
                w.pick("موقع العمل", "Work location"),
                named(&f.work_location),
            );
            let status = match f.status {
                EmployeeStatus::Active => w.pick("على رأس العمل", "Employed"),
                EmployeeStatus::Inactive => w.pick("انتهت خدمته", "Has left"),
            };
            pairs.add(w.pick("الحالة", "Status"), Some(status));
            pairs.add(
                w.pick("تاريخ التعيين", "Hire date"),
                Some(isolated(f.hire_date)),
            );
            pairs.add(
                w.pick("آخر يوم عمل", "Last working day"),
                f.end_date.map(isolated),
            );
        })
    }

    fn contracts(&self, contracts: &[Contract]) -> Section {
        let w = self.words;
        let rows = contracts
            .iter()
            .map(|contract| {
                vec![
                    match contract.contract_type {
                        ContractType::Fixed => w.pick("محدد المدة", "Fixed term"),
                        ContractType::Indefinite => w.pick("غير محدد المدة", "Open-ended"),
                    },
                    day(contract.start_date),
                    contract.end_date.map(day).unwrap_or_default(),
                    contract.probation_end_date.map(day).unwrap_or_default(),
                    contract.weekly_hours.to_string(),
                ]
            })
            .collect();
        self.table(
            "العقود",
            "Contracts",
            &[
                ("النوع", "Type"),
                ("البداية", "Start"),
                ("النهاية", "End"),
                ("نهاية التجربة", "End of probation"),
                ("ساعات الأسبوع", "Hours a week"),
            ],
            rows,
        )
    }

    fn pay(&self, latest: Option<&Contract>) -> Section {
        let iban = self.employee.iban.as_deref().map(ltr);
        self.pairs("الراتب", "Pay", |pairs, w| {
            if let Some(contract) = latest {
                for (ar, en, amount) in [
                    ("الراتب الأساسي", "Basic salary", contract.basic_salary),
                    ("بدل السكن", "Housing allowance", contract.housing_allowance),
                    ("بدلات أخرى", "Other allowances", contract.other_allowances),
                    ("الإجمالي الشهري", "Monthly total", contract.total_salary),
                ] {
                    let text = ltr(&format_money(amount.halalas()));
                    let text = format!("{text} {}", w.pick("ريال", "SAR"));
                    pairs.add(w.pick(ar, en), Some(text));
                }
            }
            pairs.add(w.pick("الآيبان", "IBAN"), iban);
        })
    }

    async fn documents(&self) -> Result<Section, AppError> {
        let w = self.words;
        let rows = people::documents::list(self.ctx, self.employee.id)
            .await?
            .items
            .iter()
            .map(|document| {
                let date = |date: &Option<RecordedDate>| {
                    date.as_ref()
                        .map(|date| w.recorded(date))
                        .unwrap_or_default()
                };
                let (ar, en) = document_name(document.document_type);
                vec![
                    w.pick(ar, en),
                    date(&document.issue_date),
                    date(&document.expiry_date),
                ]
            })
            .collect();
        Ok(self.table(
            "الوثائق",
            "Documents",
            &[
                ("الوثيقة", "Document"),
                ("تاريخ الإصدار", "Issued"),
                ("تاريخ الانتهاء", "Expires"),
            ],
            rows,
        ))
    }

    async fn qualifications(&self) -> Result<Section, AppError> {
        let w = self.words;
        let rows = people::qualifications::list(self.ctx, self.employee.id)
            .await?
            .items
            .into_iter()
            .map(|item| {
                let (ar, en) = level_name(item.level);
                vec![
                    w.pick(ar, en),
                    item.subject,
                    item.institution.unwrap_or_default(),
                    item.obtained_on.map(day).unwrap_or_default(),
                    item.expires_on.map(day).unwrap_or_default(),
                ]
            })
            .collect();
        Ok(self.table(
            "المؤهلات",
            "Qualifications",
            &[
                ("المستوى", "Level"),
                ("التخصص", "Subject"),
                ("الجهة", "Institution"),
                ("تاريخ الحصول", "Obtained"),
                ("تاريخ الانتهاء", "Expires"),
            ],
            rows,
        ))
    }

    fn home(&self, home: &EmployeeHome) -> Section {
        self.pairs(
            "السكن والبريد الشخصي",
            "Home and personal e-mail",
            |pairs, w| {
                pairs.add(
                    w.pick("البريد الشخصي", "Personal e-mail"),
                    home.personal_email.as_deref().map(ltr),
                );
                if let Some(address) = &home.national_address {
                    for (ar, en, value) in [
                        ("رقم المبنى", "Building no.", &address.building_no),
                        ("الشارع", "Street", &address.street),
                        ("الحي", "District", &address.district),
                        ("المدينة", "City", &address.city),
                        ("الرمز البريدي", "Postal code", &address.postal_code),
                        ("الرقم الإضافي", "Additional no.", &address.additional_no),
                        ("العنوان المختصر", "Short address", &address.short_address),
                    ] {
                        pairs.add(w.pick(ar, en), value.clone());
                    }
                }
                if let Some(abroad) = &home.home_country_address {
                    let place = [
                        Some(abroad.address.clone()),
                        abroad.city.clone(),
                        Some(abroad.country.clone()),
                    ]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join(" - ");
                    pairs.add(
                        w.pick("العنوان في بلده", "Address in the home country"),
                        Some(place),
                    );
                }
            },
        )
    }

    async fn emergency(&self) -> Result<Section, AppError> {
        let w = self.words;
        let rows = people::emergency::list(self.ctx, self.meta, self.employee.id)
            .await?
            .items
            .into_iter()
            .map(|contact| {
                let (ar, en) = emergency_name(contact.relationship);
                vec![
                    contact.name,
                    w.pick(ar, en),
                    ltr(&contact.phone),
                    contact.second_phone.as_deref().map(ltr).unwrap_or_default(),
                ]
            })
            .collect();
        Ok(self.table(
            "جهات الاتصال للطوارئ",
            "Emergency contacts",
            &[
                ("الاسم", "Name"),
                ("الصلة", "Relationship"),
                ("الهاتف", "Phone"),
                ("هاتف آخر", "Second phone"),
            ],
            rows,
        ))
    }

    async fn dependants(&self) -> Result<Section, AppError> {
        let w = self.words;
        let rows = people::dependants::list(self.ctx, self.meta, self.employee.id)
            .await?
            .items
            .into_iter()
            .map(|person| {
                let (ar, en) = dependant_name(person.relationship);
                vec![
                    person.name,
                    w.pick(ar, en),
                    person
                        .birth_date
                        .as_ref()
                        .map(|date| w.recorded(date))
                        .unwrap_or_default(),
                ]
            })
            .collect();
        Ok(self.table(
            "التابعون",
            "Dependants",
            &[
                ("الاسم", "Name"),
                ("الصلة", "Relationship"),
                ("تاريخ الميلاد", "Birth date"),
            ],
            rows,
        ))
    }
}

const fn document_name(kind: DocumentType) -> (&'static str, &'static str) {
    match kind {
        DocumentType::NationalId => ("الهوية الوطنية", "National ID"),
        DocumentType::Iqama => ("الإقامة", "Iqama"),
        DocumentType::Passport => ("جواز السفر", "Passport"),
        DocumentType::BorderNumber => ("رقم الحدود", "Border number"),
        DocumentType::WorkPermit => ("رخصة العمل", "Work permit"),
        DocumentType::DrivingLicense => ("رخصة القيادة", "Driving licence"),
        DocumentType::HealthCertificate => ("الشهادة الصحية", "Health certificate"),
        DocumentType::Other => ("وثيقة أخرى", "Other document"),
    }
}

const fn level_name(level: QualificationLevel) -> (&'static str, &'static str) {
    match level {
        QualificationLevel::Secondary => ("ثانوي", "Secondary school"),
        QualificationLevel::Diploma => ("دبلوم", "Diploma"),
        QualificationLevel::Bachelor => ("بكالوريوس", "Bachelor"),
        QualificationLevel::HigherDiploma => ("دبلوم عالٍ", "Higher diploma"),
        QualificationLevel::Master => ("ماجستير", "Master"),
        QualificationLevel::Doctorate => ("دكتوراه", "Doctorate"),
        QualificationLevel::ProfessionalLicense => ("رخصة مهنية", "Professional licence"),
        QualificationLevel::Training => ("دورة تدريبية", "Training"),
        QualificationLevel::Other => ("مؤهل آخر", "Other"),
    }
}

const fn emergency_name(relationship: EmergencyRelationship) -> (&'static str, &'static str) {
    match relationship {
        EmergencyRelationship::Spouse => ("الزوج أو الزوجة", "Spouse"),
        EmergencyRelationship::Parent => ("أحد الوالدين", "Parent"),
        EmergencyRelationship::Sibling => ("أخ أو أخت", "Sibling"),
        EmergencyRelationship::Child => ("ابن أو ابنة", "Child"),
        EmergencyRelationship::Relative => ("قريب", "Relative"),
        EmergencyRelationship::Friend => ("صديق", "Friend"),
        EmergencyRelationship::Other => ("صلة أخرى", "Other"),
    }
}

const fn dependant_name(relationship: DependantRelationship) -> (&'static str, &'static str) {
    match relationship {
        DependantRelationship::Husband => ("الزوج", "Husband"),
        DependantRelationship::Wife => ("الزوجة", "Wife"),
        DependantRelationship::Son => ("الابن", "Son"),
        DependantRelationship::Daughter => ("الابنة", "Daughter"),
        DependantRelationship::Father => ("الأب", "Father"),
        DependantRelationship::Mother => ("الأم", "Mother"),
        DependantRelationship::Other => ("صلة أخرى", "Other"),
    }
}

/// The inputs of `person_summary.typ`.
fn layout_inputs(
    words: Words,
    facts: &OverviewFacts,
    company: &str,
    sections: &[Section],
    today: NaiveDate,
) -> Value {
    let person = &facts.employee;
    let sections: Vec<Value> = sections
        .iter()
        .map(|section| {
            json!({
                "title": section.title,
                "pairs": section.pairs,
                "columns": section.columns,
                "rows": section.rows,
                "none": words.pick("لا يوجد شيء مسجل", "Nothing recorded"),
            })
        })
        .collect();
    json!({
        "lang": if words.ar { "ar" } else { "en" },
        "title": words.pick("ملخص ملف موظف", "Employee file summary"),
        "company": company,
        "name": words.pick(&person.full_name_ar, &person.full_name_en),
        "code": [words.pick("الرقم الوظيفي", "Employee no."), ltr(&person.employee_code)],
        "printed": [words.pick("تاريخ الطباعة", "Printed on"), isolated(today)],
        "sections": sections,
        "foot": words.pick(
            "وثيقة داخلية تحوي بيانات شخصية. لا تسلمها لغير المخولين.",
            "Internal paper with personal data. Hand it only to those entitled to it.",
        ),
        "page": [words.pick("صفحة", "Page"), words.pick("من", "of")],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts() -> OverviewFacts {
        OverviewFacts {
            employee: kernel::EmployeeRef {
                id: Uuid::from_u128(1),
                employee_code: "E-1".into(),
                full_name_ar: "موظف تجريبي".into(),
                full_name_en: "Synthetic #Employee [x]".into(),
            },
            status: EmployeeStatus::Active,
            hire_date: NaiveDate::from_ymd_opt(2025, 1, 1).unwrap(),
            end_date: None,
            legal_entity_id: Uuid::from_u128(2),
            org_unit: None,
            position: None,
            work_location: None,
            manager: None,
            contract: None,
            next_change: None,
        }
    }

    #[test]
    fn parts_are_named_once_and_at_least_one() {
        let code = |parts: &[SummaryPart]| {
            let error = check_parts(parts).unwrap_err();
            error.details[0].code.clone()
        };
        assert_eq!(code(&[]), "REQUIRED");
        assert_eq!(code(&[SummaryPart::Job, SummaryPart::Job]), "DUPLICATE");
        assert!(check_parts(&[SummaryPart::Job, SummaryPart::Pay]).is_ok());
    }

    /// Pairs, a table over a page break and an empty part, in both languages.
    #[test]
    fn the_paper_renders() {
        let sections = [
            Section {
                title: "Job".into(),
                pairs: vec![("Department".into(), "= not code #x".into())],
                columns: Vec::new(),
                rows: Vec::new(),
            },
            Section {
                title: "Documents".into(),
                pairs: Vec::new(),
                columns: vec!["Document".into(), "Expires".into()],
                rows: vec![vec!["Passport".into(), ltr("2027-01-01")]; 80],
            },
            Section {
                title: "Home".into(),
                pairs: Vec::new(),
                columns: Vec::new(),
                rows: Vec::new(),
            },
        ];
        let today = NaiveDate::from_ymd_opt(2026, 12, 17).unwrap();
        for ar in [true, false] {
            let inputs = layout_inputs(Words { ar }, &facts(), "منشأة", &sections, today);
            let pdf = documents::render_pdf(LAYOUT, &inputs)
                .unwrap_or_else(|error| panic!("{ar}: {error:?}"));
            assert!(pdf.starts_with(b"%PDF-"));
        }
    }
}
