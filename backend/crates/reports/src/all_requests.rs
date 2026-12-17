//! The list of the company's requests as a workbook (T-0206): one row a request, with whom it waits for
//! and since when. The rows are the list's own ([`approvals::overview`]): the same permission
//! (`approvals.request.read`), reach and filters, so the file never holds a request the screen does not
//! show. No amounts, no answers, no comments.

use access::Caller;
use approvals::Approvals;
use approvals::overview::{self, OverviewFilter, RequestOverviewItem};
use approvals::requests::RequestStatus;
use audit::RequestMeta;
use chrono::NaiveDate;
use kernel::{AppError, Timestamp};

use crate::ReportFile;
use crate::xlsx::{Cell, Sheet, column, render};

/// Requests of one file; more is 400 `from` TOO_MANY_ROWS (choose a shorter period).
pub const MAX_ROWS: i64 = 5_000;

/// The words of the screen (`packages/i18n/locales/ar/approvals.json`).
const fn status_ar(status: RequestStatus) -> &'static str {
    match status {
        RequestStatus::InApproval => "قيد الموافقة",
        RequestStatus::Approved => "معتمد",
        RequestStatus::Rejected => "مرفوض",
        RequestStatus::Returned => "مُعاد للتعديل",
        RequestStatus::Cancelled => "ملغى",
    }
}

/// The list as an Excel workbook (Arabic). Permission and filters as [`overview::list`]. Audited:
/// without the audit event no file leaves.
pub async fn export(
    engine: &Approvals,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    filter: &OverviewFilter,
) -> Result<ReportFile, AppError> {
    let items = overview::export_rows(engine, caller, filter, MAX_ROWS).await?;
    let now = Timestamp::from(engine.clock.now());
    let row_count = items.len();
    let book = [info_sheet(filter, &items, now), list_sheet(&items, now)];
    let bytes = tokio::task::spawn_blocking(move || render(&book))
        .await
        .map_err(|_| AppError::internal())??;
    overview::record_export(engine, caller, meta, filter, row_count).await?;
    Ok(ReportFile {
        file_name: format!("requests-{}.xlsx", saudi_day(now)),
        bytes,
        row_count,
    })
}

fn saudi_day(at: Timestamp) -> NaiveDate {
    approvals::saudi_date(at.as_datetime())
}

fn day(at: Option<Timestamp>) -> Cell {
    Cell::opt_date(at.map(saudi_day))
}

/// Whom the request waits for, in words.
fn waits_for(item: &RequestOverviewItem) -> Cell {
    if item.status != RequestStatus::InApproval {
        return Cell::Empty;
    }
    match (&item.assignee, &item.assignee_role_name_ar) {
        (Some(person), _) => Cell::text(&person.full_name_ar),
        (None, Some(role)) => Cell::text(format!("الدور: {role}")),
        (None, None) if item.assignee_membership_id.is_some() => {
            Cell::text("مستخدم ليس له سجل موظف")
        }
        (None, None) => Cell::text("دور خاص بالشركة"),
    }
}

fn info_sheet(filter: &OverviewFilter, items: &[RequestOverviewItem], now: Timestamp) -> Sheet {
    let mut rows = vec![
        vec![Cell::text("التقرير"), Cell::text("طلبات الشركة")],
        vec![Cell::text("تاريخ الإعداد"), Cell::Date(saudi_day(now))],
        vec![
            Cell::text("عدد الطلبات"),
            Cell::Int(i64::try_from(items.len()).unwrap_or(i64::MAX)),
        ],
    ];
    let mut add = |label: &str, value: Cell| rows.push(vec![Cell::text(label), value]);
    if let Some(q) = filter.q.as_deref().map(str::trim).filter(|q| !q.is_empty()) {
        add("بحث عن الموظف", Cell::text(q));
    }
    if filter.request_type_code.is_some() {
        // By its name; with no request of it in the file there is no name to show.
        let name = items.first().map(|item| item.request_type_name_ar.as_str());
        add("نوع الطلب", Cell::opt_text(name));
    }
    if let Some(status) = filter.status {
        add("الحالة", Cell::text(status_ar(status)));
    }
    if filter.overdue {
        add("المتأخرة", Cell::text("فقط ما تجاوز المدة المحددة"));
    }
    if let Some(from) = filter.from {
        add("من تاريخ", Cell::Date(from.as_naive()));
    }
    if let Some(to) = filter.to {
        add("إلى تاريخ", Cell::Date(to.as_naive()));
    }
    add("ملاحظة", Cell::text("طلبات من تشملهم صلاحيتك فقط."));
    Sheet {
        name: "معلومات التقرير",
        columns: vec![column("البند", 28.0), column("القيمة", 60.0)],
        rows,
    }
}

fn list_sheet(items: &[RequestOverviewItem], now: Timestamp) -> Sheet {
    let rows = items
        .iter()
        .map(|item| {
            let subject = item.subject.as_ref();
            let waited = item
                .waiting_since
                .map(|since| (saudi_day(now) - saudi_day(since)).num_days().max(0));
            vec![
                Cell::text(&item.request_type_name_ar),
                Cell::opt_text(subject.map(|person| person.employee_code.as_str())),
                Cell::opt_text(subject.map(|person| person.full_name_ar.as_str())),
                Cell::opt_text(
                    item.requester
                        .as_ref()
                        .map(|person| person.full_name_ar.as_str()),
                ),
                day(Some(item.submitted_at)),
                // As on the screen: the approval stands, the leave behind it does not (T-0230).
                Cell::text(if item.taken_back_at.is_some() {
                    "ملغى بعد الاعتماد"
                } else {
                    status_ar(item.status)
                }),
                waits_for(item),
                day(item.waiting_since),
                waited.map_or(Cell::Empty, Cell::Int),
                day(item.step_due_at),
                if item.overdue {
                    Cell::text("نعم")
                } else {
                    Cell::Empty
                },
                day(item.decided_at),
            ]
        })
        .collect();
    Sheet {
        name: "الطلبات",
        columns: vec![
            column("نوع الطلب", 22.0),
            column("الرقم الوظيفي", 12.0),
            column("الطلب يخص", 30.0),
            column("مقدّم الطلب", 30.0),
            column("تاريخ التقديم", 12.0),
            column("الحالة", 14.0),
            column("بانتظار", 30.0),
            column("ينتظر منذ", 12.0),
            column("أيام الانتظار", 10.0),
            column("الموعد", 12.0),
            column("متأخر", 8.0),
            column("تاريخ القرار", 12.0),
        ],
        rows,
    }
}
