//! One request on paper, with its details and every decision (T-0206): an A4 PDF in Arabic or English
//! (layout `request_print.typ`). It is what [`approvals::requests::get`] answers the same reader, laid
//! out: the same visibility, the same answers and the same amounts left out. Audited: without the audit
//! event no paper leaves. Comments and answers are never logged.

use std::collections::HashMap;

use access::Caller;
use access::pools::RoleName;
use approvals::Approvals;
use approvals::form::{FieldType, FormField};
use approvals::requests::{
    self, ApprovalRequest, HistoryEntry, HistoryEvent, RequestDetail, RequestStatus,
};
use audit::RequestMeta;
use chrono::NaiveDate;
use db::TenantTx;
use documents::{RenderError, format_money};
use kernel::{AppError, EmployeeRef, TenantContext, Timestamp};
use payroll::payslip_pdf::{PayslipLanguage, month_name};
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::handover::isolated;
use crate::request_words::{CODES, FACTS, Kind, NOT_PRINTED, label};
use crate::{ReportFile, invalid};

/// The layout (Typst source, part of the code).
pub const LAYOUT: &str = include_str!("request_print.typ");

/// The fact that holds the code of a severity of the company (T-0327).
const SEVERITY: &str = "severity";

/// Everything the paper shows, read before it is laid out.
struct Printed {
    detail: RequestDetail,
    type_ar: String,
    type_en: String,
    roles: Vec<RoleName>,
    leave_types: Vec<leave::reporting::BalanceType>,
    /// What the company calls its severities: (Arabic, English) by code.
    severities: HashMap<String, (String, String)>,
    /// The people named in the answers of the form.
    people: HashMap<Uuid, EmployeeRef>,
    /// (Arabic, English) name of the legal entity the request belongs to; `None` when nobody can say.
    company: Option<(String, String)>,
    /// First and last day of the leave it asks for.
    leave_period: Option<(NaiveDate, NaiveDate)>,
    now: Timestamp,
}

/// One detail in both languages: (label, value) in Arabic, then in English.
pub struct BriefLine {
    pub ar: [String; 2],
    pub en: [String; 2],
}

/// What a request is about, in words.
pub struct Brief {
    pub title_ar: String,
    pub title_en: String,
    pub lines: Vec<BriefLine>,
}

/// Request `id` for somebody who does a task for it, in the words of the printed one. What he may read
/// is [`approvals::task_brief`]'s decision; `None` when that is nothing. No permission check (see there).
pub async fn brief(
    engine: &Approvals,
    tenant: &TenantContext,
    id: Uuid,
) -> Result<Option<Brief>, AppError> {
    let mut tx = engine.database.begin_tenant(tenant).await?;
    let Some(found) = approvals::task_brief::of(&mut tx, id).await? else {
        return Ok(None);
    };
    let leave_period = leave_period(&mut tx, &found.detail.request).await?;
    let severities = severities_of(&mut tx, &found.detail.request).await?;
    tx.commit().await?;
    let data = Printed {
        detail: found.detail,
        type_ar: found.type_name_ar,
        type_en: found.type_name_en,
        roles: Vec::new(),
        leave_types: Vec::new(),
        severities,
        people: HashMap::new(),
        company: None,
        leave_period,
        now: Timestamp::from(engine.clock.now()),
    };
    Ok(Some(brief_of(data)))
}

fn brief_of(data: Printed) -> Brief {
    let rows = |language| {
        Words {
            data: &data,
            language,
        }
        .details()
        .0
    };
    // The same facts and answers in the same order: only the words differ.
    let lines = rows(PayslipLanguage::Ar)
        .into_iter()
        .zip(rows(PayslipLanguage::En))
        .map(|(ar, en)| BriefLine { ar, en })
        .collect();
    Brief {
        title_ar: data.type_ar,
        title_en: data.type_en,
        lines,
    }
}

/// Only a request that names a severity needs their names.
async fn severities_of(
    tx: &mut TenantTx,
    request: &ApprovalRequest,
) -> Result<HashMap<String, (String, String)>, AppError> {
    if request.facts.get(SEVERITY).is_none() {
        return Ok(HashMap::new());
    }
    discipline::severities::names(tx).await
}

async fn leave_period(
    tx: &mut TenantTx,
    request: &ApprovalRequest,
) -> Result<Option<(NaiveDate, NaiveDate)>, AppError> {
    if request.request_type_code != "leave" {
        return Ok(None);
    }
    leave::reporting::period_of(tx, request.id).await
}

/// The legal entity of the person it is about; of a payroll run, the one it names itself.
async fn company_of(
    tx: &mut TenantTx,
    request: &ApprovalRequest,
) -> Result<Option<(String, String)>, AppError> {
    if approvals::requests::about_a_month(&request.request_type_code) {
        let name = |key: &str| request.facts.get(key).and_then(Value::as_str);
        return Ok(name("legal_entity_name_ar").map(|ar| {
            let en = name("legal_entity_name_en").unwrap_or(ar);
            (ar.to_owned(), en.to_owned())
        }));
    }
    let Some(person) = people::directory::employee_facts(tx, request.subject_ref).await? else {
        return Ok(None);
    };
    Ok(tenancy::legal_entities::names(tx)
        .await?
        .into_iter()
        .find(|(id, _, _)| *id == person.legal_entity_id)
        .map(|(_, ar, en)| (ar, en)))
}

/// Request `id` as a PDF, for whoever may open it (403 / 404 as [`requests::get`]).
pub async fn pdf(
    engine: &Approvals,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    language: PayslipLanguage,
) -> Result<ReportFile, AppError> {
    let detail = requests::get(engine, caller, id).await?;
    let request_type =
        approvals::designer::get_type(engine, caller, detail.request.request_type_id).await?;
    let now = engine.clock.now();
    let mut tx = engine
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let roles = access::pools::all(&mut tx).await?;
    let leave_types = if ["leave", leave::changes::APPROVAL_TYPE_CODE]
        .contains(&detail.request.request_type_code.as_str())
    {
        leave::reporting::type_names(&mut tx, approvals::saudi_date(now)).await?
    } else {
        Vec::new()
    };
    let named = people_in_answers(&detail);
    let people = engine.org.names(&mut tx, &named).await?;
    let company = company_of(&mut tx, &detail.request).await?;
    let leave_period = leave_period(&mut tx, &detail.request).await?;
    let severities = severities_of(&mut tx, &detail.request).await?;
    tx.commit().await?;
    let data = Printed {
        detail,
        type_ar: request_type.name_ar,
        type_en: request_type.name_en,
        roles,
        leave_types,
        severities,
        people,
        company,
        leave_period,
        now: Timestamp::from(now),
    };
    let inputs = layout_inputs(&data, language);
    let bytes = tokio::task::spawn_blocking(move || documents::render_pdf(LAYOUT, &inputs))
        .await
        .map_err(|_| AppError::internal())?
        .map_err(|error| match error {
            RenderError::TooLarge => invalid("request_id", "TOO_LONG"),
            // The kind only: never the inputs (personal data).
            error => {
                tracing::error!(error = %error, "request print failed");
                AppError::internal()
            }
        })?;
    requests::record_print(engine, caller, meta, id).await?;
    Ok(ReportFile {
        file_name: format!("request-{}.pdf", number(id).to_lowercase()),
        bytes,
        row_count: 1,
    })
}

// --- words ----------------------------------------------------------------------------------------

/// The number of a request on every screen: the last eight characters of its id.
fn number(id: Uuid) -> String {
    let id = id.simple().to_string().to_uppercase();
    id.chars().skip(24).collect()
}

const fn status_words(status: RequestStatus) -> (&'static str, &'static str) {
    match status {
        RequestStatus::InApproval => ("قيد الموافقة", "In approval"),
        RequestStatus::Approved => ("معتمد", "Approved"),
        RequestStatus::Rejected => ("مرفوض", "Rejected"),
        RequestStatus::Returned => ("مُعاد للتعديل", "Returned for changes"),
        RequestStatus::Cancelled => ("ملغى", "Cancelled"),
    }
}

/// What happened, with the reason the system wrote (`approval_history.reason`).
fn event_words(event: HistoryEvent, reason: Option<&str>) -> (&'static str, &'static str) {
    match (event, reason.unwrap_or_default()) {
        (HistoryEvent::Submit, _) => ("أُرسل الطلب", "Request submitted"),
        (HistoryEvent::Resubmit, _) => {
            ("أُعيد إرسال الطلب بعد التعديل", "Resubmitted after changes")
        }
        (HistoryEvent::Approve, _) => ("اعتُمد", "Approved"),
        (HistoryEvent::Reject, _) => ("رُفض", "Rejected"),
        (HistoryEvent::Return, _) => ("أُعيد للتعديل", "Returned for changes"),
        (HistoryEvent::Delegate, "handed_over") => {
            ("أُعطيت الخطوة لشخص آخر", "Step given to somebody else")
        }
        (HistoryEvent::Delegate, _) => ("فُوِّض", "Delegated"),
        (HistoryEvent::Cancel, _) => ("أُلغي الطلب", "Request cancelled"),
        (HistoryEvent::Remind, _) => ("ذُكِّر المعتمِد", "Approver reminded"),
        (HistoryEvent::Skip, "no_actor") => (
            "تُخطّيت الخطوة: لا يوجد من يعتمدها",
            "Step skipped: nobody can approve it",
        ),
        (HistoryEvent::Skip, "no_department_head") => (
            "تُخطّيت الخطوة: لا يوجد رئيس قسم يمكنه اعتمادها",
            "Step skipped: there is no department head who can approve it",
        ),
        (HistoryEvent::Skip, "self_actor") => (
            "تُخطّيت الخطوة: معتمدها هو صاحب الطلب",
            "Step skipped: its approver is the person the request is for",
        ),
        (HistoryEvent::Skip, "chosen_person_left") => (
            "تُخطّيت الخطوة: الشخص المختار لها ليس مستخدماً نشطاً في الشركة",
            "Step skipped: the person chosen for it is not an active user of the company",
        ),
        (HistoryEvent::Skip, _) => (
            "تم التخطي تلقائياً بعد تجاوز المدة المحددة",
            "Skipped automatically after the time limit passed",
        ),
        (HistoryEvent::Escalate, "no_actor") => (
            "حُوّلت الخطوة: لا يوجد من يعتمدها",
            "Step handed on: nobody can approve it",
        ),
        (HistoryEvent::Escalate, "no_department_head") => (
            "حُوّلت الخطوة: لا يوجد رئيس قسم يمكنه اعتمادها",
            "Step handed on: there is no department head who can approve it",
        ),
        (HistoryEvent::Escalate, "self_actor") => (
            "حُوّلت الخطوة: معتمدها هو صاحب الطلب",
            "Step handed on: its approver is the person the request is for",
        ),
        (HistoryEvent::Escalate, "chosen_person_left") => (
            "حُوّلت الخطوة: الشخص المختار لها ليس مستخدماً نشطاً في الشركة",
            "Step handed on: the person chosen for it is not an active user of the company",
        ),
        (HistoryEvent::Escalate, _) => (
            "صُعِّد بعد تجاوز المدة المحددة",
            "Escalated after the time limit passed",
        ),
    }
}

/// Reads the data in one language.
struct Words<'a> {
    data: &'a Printed,
    language: PayslipLanguage,
}

impl Words<'_> {
    fn pick<'t>(&self, ar: &'t str, en: &'t str) -> &'t str {
        match self.language {
            PayslipLanguage::Ar => ar,
            PayslipLanguage::En => en,
        }
    }

    fn person(&self, person: &EmployeeRef) -> String {
        self.pick(&person.full_name_ar, &person.full_name_en)
            .to_owned()
    }

    /// Somebody by his name; a member without an employee record has none.
    fn member(&self, person: Option<&EmployeeRef>) -> String {
        match person {
            Some(person) => self.person(person),
            None => {
                let nameless = (
                    "مستخدم ليس له سجل موظف",
                    "A user without an employee record",
                );
                self.pick(nameless.0, nameless.1).to_owned()
            }
        }
    }

    /// A role by its name, never its code.
    fn role(&self, code: &str) -> String {
        match self.data.roles.iter().find(|role| role.code == code) {
            Some(role) => {
                let name = self.pick(&role.name_ar, &role.name_en);
                format!("{}: {name}", self.pick("الدور", "Role"))
            }
            None => self
                .pick("دور خاص بالشركة", "A role of the company")
                .to_owned(),
        }
    }

    fn money(&self, halalas: i64) -> String {
        format!(
            "{} {}",
            ltr(&format_money(halalas)),
            self.pick("ر.س", "SAR")
        )
    }

    fn separator(&self) -> &'static str {
        self.pick("، ", ", ")
    }

    /// The codes of `fact` in words; `None` when one of them has none.
    fn codes(&self, fact: &str, value: &str) -> Option<String> {
        let mut words = Vec::new();
        for code in value.split(',').map(str::trim) {
            // The company names its severities itself; the words in the code are for one that it has no row of.
            if fact == SEVERITY
                && let Some((ar, en)) = self.data.severities.get(code)
            {
                words.push(self.pick(ar, en));
                continue;
            }
            let (_, _, ar, en) = CODES
                .iter()
                .find(|(of, known, _, _)| *of == fact && *known == code)?;
            words.push(self.pick(ar, en));
        }
        Some(words.join(self.separator()))
    }

    fn fact(&self, key: &str, kind: Kind, facts: &Map<String, Value>) -> Option<String> {
        let value = facts.get(key)?;
        match kind {
            Kind::Money => Some(self.money(value.as_i64()?)),
            Kind::Count => Some(value.as_i64()?.to_string()),
            Kind::Share => Some(ltr(&format!("{}%", decimal(value.as_i64()?, 2)))),
            Kind::Months => {
                let months: Vec<String> = value
                    .as_str()?
                    .split(',')
                    .map(|month| month_name(month.trim(), self.language))
                    .collect();
                Some(months.join(self.separator()))
            }
            Kind::Day => day(value.as_str()?),
            Kind::Time => Some(ltr(value.as_str()?)),
            Kind::Words => Some(value.as_str()?.to_owned()),
            Kind::Code => self.codes(key, value.as_str()?),
            Kind::LeaveType => {
                let code = value.as_str()?;
                let known = self.data.leave_types.iter().find(|one| one.code == code)?;
                Some(self.pick(&known.name_ar, &known.name_en).to_owned())
            }
            Kind::YesNo => {
                let yes = value.as_bool()?;
                let words = if yes {
                    ("نعم", "Yes")
                } else {
                    ("لا", "No")
                };
                Some(self.pick(words.0, words.1).to_owned())
            }
            Kind::Name(english) => {
                let ar = value.as_str()?;
                let en = facts.get(english).and_then(Value::as_str);
                Some(self.pick(ar, en.unwrap_or(ar)).to_owned())
            }
        }
    }

    /// One answer of the form; `None` when it was left empty.
    fn answer(&self, field: &FormField, value: &Value) -> Option<String> {
        let option = |code: &str| {
            let found = field
                .options
                .iter()
                .find(|option| option.code.as_deref() == Some(code))?;
            Some(self.pick(&found.label_ar, &found.label_en).to_owned())
        };
        match field.field_type {
            FieldType::ShortText | FieldType::LongText => value.as_str().map(str::to_owned),
            FieldType::Number => {
                let decimals = u32::from(field.decimals.unwrap_or(0));
                Some(ltr(&decimal(value.as_i64()?, decimals)))
            }
            FieldType::Amount => Some(self.money(value.as_i64()?)),
            FieldType::Date => day(value.as_str()?),
            FieldType::DateRange => {
                let end = |key: &str| value.get(key).and_then(Value::as_str).and_then(day);
                let (from, to) = (end("from")?, end("to")?);
                Some(format!("{from} {} {to}", self.pick("إلى", "to")))
            }
            FieldType::SingleChoice => option(value.as_str()?),
            FieldType::MultiChoice => {
                let chosen: Vec<String> = value
                    .as_array()?
                    .iter()
                    .filter_map(|code| option(code.as_str()?))
                    .collect();
                Some(chosen.join(self.separator()))
            }
            FieldType::YesNo => {
                let (ar, en) = if value.as_bool()? {
                    ("نعم", "Yes")
                } else {
                    ("لا", "No")
                };
                Some(self.pick(ar, en).to_owned())
            }
            // The files themselves are opened on the request.
            FieldType::Attachment => {
                let count = value.as_array()?.len();
                Some(format!("{} {count}", self.pick("عدد الملفات:", "Files:")))
            }
            FieldType::Employee => {
                let id = employee_id(value)?;
                Some(self.member(self.data.people.get(&id)))
            }
        }
    }

    /// The details, and how many of them the paper has no words for (counted, never printed as codes).
    fn details(&self) -> (Vec<[String; 2]>, usize) {
        let detail = &self.data.detail;
        let none = Map::new();
        let facts = detail.request.facts.as_object().unwrap_or(&none);
        let code = detail.request.request_type_code.as_str();
        let builtin = approvals::request_names::builtin_facts(code).is_some();
        let mut rows = Vec::new();
        if let Some((from, to)) = self.data.leave_period {
            for (ar, en, day) in [
                ("أول يوم في الإجازة", "First day of the leave", from),
                ("آخر يوم في الإجازة", "Last day of the leave", to),
            ] {
                rows.push([self.pick(ar, en).to_owned(), isolated(day)]);
            }
        }
        let mut unknown = 0;
        for (key, ar, en, kind) in FACTS.iter().filter(|_| builtin) {
            match self.fact(key, *kind, facts) {
                Some(value) => {
                    let (ar, en) = label(code, key, (*ar, *en));
                    rows.push([self.pick(ar, en).to_owned(), value]);
                }
                None if says_something(facts.get(*key)) => unknown += 1,
                None => {}
            }
        }
        for (key, value) in facts {
            let known = builtin
                && (NOT_PRINTED.contains(&key.as_str())
                    || FACTS.iter().any(|(fact, _, _, _)| fact == key));
            // The copies of the answers are printed as answers.
            if !known && !approvals::form::is_field_key(key) && says_something(Some(value)) {
                unknown += 1;
            }
        }
        if let Some(answers) = detail.answers.as_ref().and_then(Value::as_object) {
            for field in &detail.form_fields {
                let given = field.key.as_ref().and_then(|key| answers.get(key));
                if let Some(value) = given.and_then(|value| self.answer(field, value)) {
                    let label = self.pick(&field.label_ar, &field.label_en);
                    rows.push([label.to_owned(), value]);
                }
            }
        }
        (rows, unknown)
    }

    /// When, what, who, comment.
    fn decision(&self, entry: &HistoryEntry) -> [String; 4] {
        let (ar, en) = event_words(entry.event, entry.reason.as_deref());
        let mut what = vec![self.pick(ar, en).to_owned()];
        if let Some(step) = entry.step {
            what.push(format!("{} {step}", self.pick("الخطوة", "Step")));
        }
        if self.data.detail.request.round > 1 {
            what.push(format!("{} {}", self.pick("الجولة", "Round"), entry.round));
        }
        let mut who = vec![if entry.actor_membership_id.is_some() {
            self.member(entry.actor.as_ref())
        } else {
            self.pick("النظام", "The system").to_owned()
        }];
        if entry.on_behalf_of_membership_id.is_some() {
            let name = self.member(entry.on_behalf_of.as_ref());
            // A row of the system names the chosen person who could not take the step.
            let words = if entry.actor_membership_id.is_some() {
                self.pick("نيابةً عن", "on behalf of")
            } else {
                self.pick("بدلاً من", "instead of")
            };
            who.push(format!("{words} {name}"));
        }
        // Taken over from a role in which nobody could decide: there is no name to print.
        let taken_over = matches!(entry.reason.as_deref(), Some("in_place" | "handed_over"));
        if taken_over && entry.on_behalf_of_membership_id.is_none() {
            let nobody = self.pick(
                "لم يكن في الدور من يبتّ في الخطوة",
                "Nobody in the role could decide this step",
            );
            what.push(nobody.to_owned());
        }
        let to = if entry.to_membership_id.is_some() {
            Some(self.member(entry.to.as_ref()))
        } else {
            entry.to_role_code.as_deref().map(|code| self.role(code))
        };
        if let Some(to) = to {
            who.push(format!("{} {to}", self.pick("إلى", "to")));
        }
        [
            moment(entry.occurred_at),
            what.join("\n"),
            who.join("\n"),
            entry.comment.clone().unwrap_or_default(),
        ]
    }
}

/// Numbers and days in a left-to-right isolate: bare digits turn around inside Arabic text.
fn ltr(text: &str) -> String {
    format!("\u{2066}{text}\u{2069}")
}

/// «2026-12-02 09:30» in Saudi Arabia.
fn moment(at: Timestamp) -> String {
    let local = at.as_datetime() + chrono::Duration::hours(3);
    ltr(&local.format("%Y-%m-%d %H:%M").to_string())
}

fn day(text: &str) -> Option<String> {
    text.parse::<NaiveDate>().ok().map(isolated)
}

/// `null` and an empty text say nothing: nothing is kept back.
fn says_something(value: Option<&Value>) -> bool {
    value.is_some_and(|value| !value.is_null() && value.as_str() != Some(""))
}

fn employee_id(value: &Value) -> Option<Uuid> {
    value.as_str().and_then(|id| Uuid::try_parse(id).ok())
}

/// `value` in units of 10^-decimals (a form allows 0 to 2).
fn decimal(value: i64, decimals: u32) -> String {
    let sign = if value < 0 { "-" } else { "" };
    let abs = value.unsigned_abs();
    match decimals {
        0 => value.to_string(),
        1 => format!("{sign}{}.{}", abs / 10, abs % 10),
        _ => format!("{sign}{}.{:02}", abs / 100, abs % 100),
    }
}

fn people_in_answers(detail: &RequestDetail) -> Vec<Uuid> {
    let Some(answers) = &detail.answers else {
        return Vec::new();
    };
    detail
        .form_fields
        .iter()
        .filter(|field| field.field_type == FieldType::Employee)
        .filter_map(|field| employee_id(answers.get(field.key.as_deref()?)?))
        .collect()
}

// --- the paper ------------------------------------------------------------------------------------

/// Who, when and whom it waits for.
fn header_rows(words: &Words<'_>) -> Vec<[String; 2]> {
    let request = &words.data.detail.request;
    let mut rows = Vec::new();
    let mut add = |ar: &str, en: &str, value: String| {
        rows.push([words.pick(ar, en).to_owned(), value]);
    };
    // A payroll run is about nobody: its subject is only the person who sent it (T-0191).
    if let Some(subject) = &request.subject
        && !approvals::requests::about_a_month(&request.request_type_code)
    {
        let name = words.person(subject);
        let code = ltr(&subject.employee_code);
        add("الطلب يخص", "About", format!("{name} · {code}"));
    }
    let sender = words.member(request.requester.as_ref());
    add("مقدّم الطلب", "Sent by", sender);
    add("تاريخ التقديم", "Sent on", moment(request.submitted_at));
    if let Some(decided) = request.decided_at {
        add("تاريخ القرار", "Decided on", moment(decided));
    }
    if let Some(at) = request.taken_back_at {
        add("تاريخ الإلغاء", "Cancelled on", moment(at));
    }
    if request.status == RequestStatus::InApproval {
        let whom = match &request.assignee_role_code {
            Some(code) => words.role(code),
            None => words.member(request.assignee.as_ref()),
        };
        add("بانتظار", "Waiting for", whom);
        if let Some(due) = request.step_due_at {
            add("الموعد", "Due", moment(due));
        }
    }
    rows
}

/// The inputs of `request_print.typ`.
fn layout_inputs(data: &Printed, language: PayslipLanguage) -> Value {
    let words = Words { data, language };
    let request = &data.detail.request;
    let (ar, en) = if request.taken_back_at.is_some() {
        ("ملغى بعد الاعتماد", "Cancelled after approval")
    } else {
        status_words(request.status)
    };
    let mut status = words.pick(ar, en).to_owned();
    if let Some(step) = request.current_step {
        let steps = data.detail.steps.len();
        status = match language {
            PayslipLanguage::Ar => format!("{status} (الخطوة {step} من {steps})"),
            PayslipLanguage::En => format!("{status} (step {step} of {steps})"),
        };
    }
    let (rows, unknown) = words.details();
    let mut notes = Vec::new();
    if data.detail.facts_withheld {
        let hidden = (
            "لا تظهر المبالغ هنا: صلاحيتك لا تشملها.",
            "Amounts are not shown: your access does not include them.",
        );
        notes.push(words.pick(hidden.0, hidden.1).to_owned());
    }
    if unknown > 0 {
        let more = (
            "معلومات أخرى في الطلب لا تظهر هنا:",
            "Other details of the request that are not shown here:",
        );
        notes.push(format!("{} {unknown}", words.pick(more.0, more.1)));
    }
    let history = &data.detail.history;
    let decisions: Vec<[String; 4]> = history.iter().map(|entry| words.decision(entry)).collect();
    let reference = ltr(&format!("#{}", number(request.id)));
    json!({
        "lang": words.pick("ar", "en"),
        "company": data.company.as_ref().map(|(ar, en)| words.pick(ar, en)),
        "title": words.pick(&data.type_ar, &data.type_en),
        "number": format!("{} {reference}", words.pick("رقم الطلب", "Request")),
        "status": status,
        "facts": header_rows(&words),
        "details": {
            "title": words.pick("تفاصيل الطلب", "Details"),
            "rows": rows,
            "empty": words.pick("لم تُدخل تفاصيل.", "No details were entered."),
            "note": (!notes.is_empty()).then(|| notes.join("\n")),
        },
        "decisions": {
            "title": words.pick("السجل والقرارات", "History and decisions"),
            "columns": [
                words.pick("الوقت", "When"),
                words.pick("ما حدث", "What"),
                words.pick("بواسطة", "Who"),
                words.pick("التعليق", "Comment"),
            ],
            "rows": decisions,
        },
        "foot": format!("{} {}", words.pick("طُبع في", "Printed on"), moment(data.now)),
        "page": [words.pick("صفحة", "Page"), words.pick("من", "of")],
    })
}

#[cfg(test)]
mod tests {
    use approvals::requests::ApprovalRequest;

    use super::*;

    fn person() -> EmployeeRef {
        EmployeeRef {
            id: Uuid::from_u128(7),
            employee_code: "E-0007".to_owned(),
            full_name_ar: "سارة المثالي".to_owned(),
            full_name_en: "Sara Sample".to_owned(),
        }
    }

    fn at(text: &str) -> Timestamp {
        let instant = chrono::DateTime::parse_from_rfc3339(text).unwrap();
        Timestamp::from(instant.to_utc())
    }

    /// With a reason: written by the system, handing the step to HR.
    fn entry(event: HistoryEvent, reason: Option<&str>, comment: Option<&str>) -> HistoryEntry {
        let by_person = reason.is_none();
        HistoryEntry {
            id: Uuid::from_u128(3),
            request_id: Uuid::from_u128(1),
            round: 1,
            step: Some(1),
            event,
            actor_membership_id: by_person.then(|| Uuid::from_u128(9)),
            on_behalf_of_membership_id: None,
            to_membership_id: None,
            to_role_code: reason.map(|_| "hr_admin".to_owned()),
            reason: reason.map(str::to_owned),
            comment: comment.map(str::to_owned),
            occurred_at: at("2026-12-15T22:30:00Z"),
            acted_as: if by_person {
                requests::ActedAs::Own
            } else {
                requests::ActedAs::System
            },
            actor: by_person.then(person),
            on_behalf_of: None,
            to: None,
        }
    }

    fn data(code: &str, facts: Value, history: Vec<HistoryEntry>) -> Printed {
        Printed {
            detail: RequestDetail {
                request: ApprovalRequest {
                    id: Uuid::from_u128(0xabcd_ef12),
                    request_type_id: Uuid::from_u128(2),
                    request_type_code: code.to_owned(),
                    requester_membership_id: Uuid::from_u128(9),
                    subject_ref: Uuid::from_u128(7),
                    entity_ref: None,
                    facts,
                    status: RequestStatus::InApproval,
                    round: 1,
                    chain_id: Uuid::from_u128(4),
                    chain_version: 1,
                    current_step: Some(1),
                    assignee_membership_id: None,
                    assignee_role_code: Some("hr_admin".to_owned()),
                    activation: 1,
                    step_due_at: None,
                    submitted_at: at("2026-12-15T22:30:00Z"),
                    decided_at: None,
                    requester: Some(person()),
                    subject: Some(person()),
                    assignee: None,
                    form_version: None,
                    taken_back_at: None,
                    approve_refusal: None,
                    bulk_refusal: None,
                    attachment_count: 0,
                },
                steps: Vec::new(),
                history,
                form_version: None,
                answers: None,
                form_fields: Vec::new(),
                facts_withheld: false,
                can_decide: false,
                can_approve: false,
                last_reminded_at: None,
                can_remind: false,
                requester_work: None,
                can_act_for: false,
                can_return: false,
                can_cancel: false,
                can_resubmit: false,
            },
            type_ar: "سلفة".to_owned(),
            type_en: "Loan".to_owned(),
            roles: vec![RoleName {
                id: Uuid::from_u128(5),
                code: "hr_admin".to_owned(),
                name_ar: "مدير الموارد البشرية".to_owned(),
                name_en: "HR admin".to_owned(),
            }],
            severities: HashMap::from([(
                "SEV_X".to_owned(),
                ("جسيمة جدا".to_owned(), "Very serious".to_owned()),
            )]),
            leave_types: vec![leave::reporting::BalanceType {
                code: "annual".to_owned(),
                name_ar: "سنوية".to_owned(),
                name_en: "Annual".to_owned(),
            }],
            people: HashMap::new(),
            company: Some(("منشأة تجريبية".to_owned(), "Synthetic Entity".to_owned())),
            leave_period: None,
            now: at("2026-12-16T09:00:00Z"),
        }
    }

    #[test]
    fn details_are_in_words_and_never_codes() {
        let facts = json!({"kind": "LOAN", "principal": 123_450, "installment_count": 4, "monthly_amount": 40_000,
            "installment_share_bp": 3_333, "first_month": "2027-01", "warnings": "MAX_AMOUNT,PROBATION"});
        let inputs = layout_inputs(&data("loan", facts, vec![]), PayslipLanguage::En);
        let rows = inputs["details"]["rows"].to_string();
        for text in [
            "1,234.50",
            "Monthly installment, the largest one",
            "400.00",
            "January 2027",
            "33.33%",
            "Amount is above the maximum, The employee is on probation",
        ] {
            assert!(rows.contains(text), "{text} missing in {rows}");
        }
        assert!(!rows.contains("MAX_AMOUNT"));
        assert_eq!(inputs["details"]["note"], Value::Null);
        assert_eq!(inputs["number"], "Request \u{2066}#ABCDEF12\u{2069}");
        // A code nobody gave words to is counted, not printed.
        let odd = json!({"kind": "BARTER", "first_month": null});
        let inputs = layout_inputs(&data("loan", odd, vec![]), PayslipLanguage::En);
        assert!(!inputs.to_string().contains("BARTER"));
        let note = inputs["details"]["note"].as_str().unwrap();
        assert!(note.ends_with("here: 1"), "{note}");
    }

    /// T-0327: a severity by the name the company gave it, also one it added; its code never stands on the paper.
    #[test]
    fn a_severity_is_printed_by_its_name() {
        let printed = |code: &str, language| {
            let data = data("violation_report", json!({"severity": code}), vec![]);
            layout_inputs(&data, language)["details"]["rows"].to_string()
        };
        let own = printed("SEV_X", PayslipLanguage::Ar);
        assert!(own.contains("جسيمة جدا") && !own.contains("SEV_X"));
        assert!(printed("SEV_X", PayslipLanguage::En).contains("Very serious"));
        assert!(printed("HIGH", PayslipLanguage::En).contains("High"));
        assert!(!printed("SEV_Y", PayslipLanguage::En).contains("SEV_Y"));
    }

    /// T-0230: from when to when, for whom, and that it was taken back although it was approved.
    #[test]
    fn a_leave_says_its_days_its_company_and_that_it_was_taken_back() {
        let facts = json!({"leave_type_code": "annual", "days": 3});
        let mut data = data("leave", facts, vec![]);
        let day = |day| NaiveDate::from_ymd_opt(2026, 12, day).unwrap();
        data.leave_period = Some((day(20), day(22)));
        data.detail.request.status = RequestStatus::Approved;
        data.detail.request.current_step = None;
        let inputs = layout_inputs(&data, PayslipLanguage::En);
        assert_eq!(inputs["company"], "Synthetic Entity");
        assert_eq!(inputs["status"], "Approved");
        assert_eq!(
            inputs["details"]["rows"][0],
            json!(["First day of the leave", "\u{2066}2026-12-20\u{2069}"])
        );
        assert_eq!(
            inputs["details"]["rows"][1][1],
            "\u{2066}2026-12-22\u{2069}"
        );
        data.detail.request.taken_back_at = Some(at("2026-12-16T08:00:00Z"));
        let inputs = layout_inputs(&data, PayslipLanguage::Ar);
        assert_eq!(inputs["status"], "ملغى بعد الاعتماد");
        assert!(inputs["facts"].to_string().contains("تاريخ الإلغاء"));
        for language in [PayslipLanguage::Ar, PayslipLanguage::En] {
            let pdf = documents::render_pdf(LAYOUT, &layout_inputs(&data, language)).unwrap();
            assert!(pdf.starts_with(b"%PDF"));
        }
    }

    /// Every fact a module sends is printed, or left out on purpose.
    #[test]
    fn every_builtin_fact_has_words() {
        for code in approvals::kinds::codes() {
            for fact in approvals::request_names::builtin_facts(code).unwrap() {
                let printed = FACTS.iter().any(|(key, _, _, _)| key == fact);
                assert!(printed || NOT_PRINTED.contains(fact), "{code} {fact}");
            }
        }
    }

    #[test]
    fn decimals_follow_the_field() {
        assert_eq!(decimal(1_205, 2), "12.05");
        assert_eq!(decimal(-5, 1), "-0.5");
        assert_eq!(decimal(7, 0), "7");
    }

    /// T-0206: a decision taken over says in whose place, or that the role had nobody.
    #[test]
    fn a_step_taken_over_says_from_whom() {
        let nobody = "Nobody in the role could decide this step";
        let mut line = entry(
            HistoryEvent::Approve,
            Some("in_place"),
            Some("Synthetic reason"),
        );
        line.to_role_code = None;
        line.actor_membership_id = Some(Uuid::from_u128(8));
        line.actor = Some(person());
        let printed = |line: &HistoryEntry| {
            let data = data("letter", json!({}), vec![line.clone()]);
            let inputs = layout_inputs(&data, PayslipLanguage::En);
            inputs["decisions"]["rows"][0].to_string()
        };
        assert!(printed(&line).contains(nobody));
        line.on_behalf_of_membership_id = Some(Uuid::from_u128(9));
        line.on_behalf_of = Some(person());
        let row = printed(&line);
        assert!(!row.contains(nobody) && row.contains("on behalf of Sara Sample"));
    }

    /// Both languages typeset, with markup in a comment as plain text and a long history.
    #[test]
    fn the_paper_compiles() {
        let long = "ملاحظة طويلة #sys.inputs *نص* ".repeat(60);
        let mut history = vec![
            entry(HistoryEvent::Submit, None, None),
            entry(HistoryEvent::Escalate, Some("timeout"), None),
        ];
        history.extend((0..30).map(|_| entry(HistoryEvent::Return, None, Some(&long))));
        let data = data(
            "leave",
            json!({"leave_type_code": "annual", "days": 3}),
            history,
        );
        for language in [PayslipLanguage::Ar, PayslipLanguage::En] {
            let pdf = documents::render_pdf(LAYOUT, &layout_inputs(&data, language)).unwrap();
            assert!(pdf.starts_with(b"%PDF"));
        }
    }
}
