//! The OpenAPI document generated from code (utoipa), served at `/openapi.json`.
//!
//! ADR-0005: `contracts/openapi.yaml` (hand-written) is the source of truth. This generated
//! document exists so CI can diff the two (`contracts/tools`); it is not edited by hand.
//! Paths come from the routes registered in [`crate::routes::documented`] (T-0031), so a route
//! cannot be served without appearing here. Every schema in the YAML's `components.schemas`
//! must be listed below (the wire convention types too, even before an endpoint uses them), or
//! the diff fails.

use axum::extract::State;
use utoipa::OpenApi;

use crate::error::{ErrorBody, ErrorResponse};
use crate::extract::ApiJson;
use crate::routes::AppState;
use crate::routes::health::{HealthResponse, HealthStatus};

/// Document-level parts: info, shared schemas, tags. Paths are added by the router.
#[derive(OpenApi)]
#[openapi(
    info(
        title = "Datropix HR API",
        description = "The one public API used by the web and mobile apps (ADR-0005)."
    ),
    components(schemas(
        HealthResponse,
        HealthStatus,
        ErrorResponse,
        ErrorBody,
        kernel::ErrorCode,
        kernel::FieldError,
        kernel::Money,
        kernel::CivilDate,
        kernel::HijriDate,
        kernel::CalendarSource,
        kernel::RecordedDate,
        kernel::Timestamp,
        kernel::PageInfo,
        // T-0238: the conditions of `custom_filters` (sent as JSON text in a query parameter).
        people::custom_fields::CustomFieldCondition,
        people::custom_fields::CustomFieldTest,
        // T-0284: used only as a query parameter of the list of employee rules.
        attendance::rules::RuleKind
    )),
    tags(
        (name = "ops", description = "Operational endpoints (health, API description)."),
        (name = "tenancy", description = "Company profile, legal entities, settings and feature flags."),
        (name = "settings", description = "Settings hub (T-0146) — the sections a user may open and the company setup checklist."),
        (name = "audit", description = "The append-only audit log."),
        (name = "access", description = "Roles, permissions, role assignments and the company's users."),
        (name = "auth", description = "Sign-in through Keycloak, the session, company switch and sign-out."),
        (name = "approvals", description = "Request types, approval chains, requests, decisions, delegations and approval history."),
        (name = "people", description = "Employees, org units, positions, identity documents, contracts and employment history."),
        (name = "leave", description = "Leave types (labour-law parameters), public holidays, balances and leave requests."),
        (name = "time", description = "Attendance: shifts and assignments, punches (manual and biometric file import), daily attendance, the monthly summary and corrections."),
        (name = "payroll", description = "Payroll: pay components, GOSI rates, monthly runs (approval and manual lock), payslips, the month-over-month comparison and the WPS bank file (export only)."),
        (name = "loans", description = "Loans and salary advances: request through approvals, monthly installment schedule deducted by payroll, early settlement, outstanding balance."),
        (name = "eos", description = "End of service: Labour Law Art. 84/85/111 rules as data, DRAFT settlements (award, leave encashment, outstanding loans), confirmation by a person through approvals, settlement document data."),
        (name = "letters", description = "HR letters: company templates in Arabic and English, requests through approvals, the PDF generated on approval (Typst) with a verification code + QR, and the public verification of a printed letter."),
        (name = "custody", description = "Custody (asset catalog): assign assets to employees with condition and signed acknowledgement, returns, outstanding custody and the end-of-service clearance."),
        (name = "discipline", description = "Discipline: the violation and penalty table of the work regulation as data, recorded violations with investigation, 180-day repeat count, penalty approval through approvals, payroll deduction of approved money penalties."),
        (name = "today", description = "The Today board: expiring documents, contract and probation ends, approvals, absences, new hires, birthdays, headcount and alerts."),
        (name = "alerts", description = "Notifications and proactive alerts (T-0130): your own in-app notifications (events such as an approval waiting for you, a decided request, a ready letter or payslip, custody, violations, bank-account changes) and the daily scan (expiring documents, contract / probation ends, unacknowledged custody, approvals pending too long) at the company's lead days. In-app, and by e-mail when the company turns it on (T-0173): the company's mail server settings, a test mail, and each person's e-mail choices."),
        (name = "me", description = "Employee self-service: the employee home summary, own payslips of locked runs (JSON + PDF) and own violations. Only ever the caller's own employee record."),
        (name = "reports", description = "Reports for the people in your scope, each as JSON and as an Excel workbook (Arabic, right-to-left, audited export): headcount, attendance summary, leave balances and usage, payroll summary per run, expiring documents and contracts, end-of-service liability, outstanding loans, discipline summary. Never identity numbers or IBAN."),
        (name = "tasks", description = "Tasks (T-0148): manual and automatic follow-up tasks, record-proven close (Rule P), role pools, checklists, comments, timeline, repeating tasks, templates, rules and the tasks report."),
        (name = "files", description = "Uploaded files (T-0111): declare, send the bytes, safety check, open through a short link. The module that owns the record decides who may attach, open and remove."),
        (name = "privacy", description = "Privacy (PDPL, T-0242): legal holds that keep an employee's personal data from the retention job while a case is open."),
        (name = "operations", description = "Queued operations (T-0244): a long action sent with `Prefer: respond-async` and an `Idempotency-Key` answers 202 with an operation; read it here until it is finished."),
        (name = "prehire", description = "A new hire fills his own file before day one (T-0264): his pre-hire space only, the privacy notice, save and send. Nothing reaches the employee file until HR reviews it.")
    ),
    modifiers(&SecuritySchemes)
)]
pub struct ApiDoc;

/// The two credentials of a browser request (QA m4 on PR #246): the session cookie and, on every
/// state-changing request, the CSRF token header.
struct SecuritySchemes;

impl utoipa::Modify for SecuritySchemes {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        use utoipa::openapi::security::{ApiKey, ApiKeyValue, SecurityScheme};
        let components = openapi.components.get_or_insert_with(Default::default);
        components.add_security_scheme(
            "session",
            SecurityScheme::ApiKey(ApiKey::Cookie(ApiKeyValue::with_description(
                identity::SESSION_COOKIE,
                "The session cookie (HttpOnly; set by completeLogin / switchCompany). Every /v1 \
                 operation that needs a signed-in user reads it; without a live session: 401.",
            ))),
        );
        components.add_security_scheme(
            "csrf",
            SecurityScheme::ApiKey(ApiKey::Header(ApiKeyValue::with_description(
                "X-CSRF-Token",
                "Required on every state-changing request (not GET/HEAD/OPTIONS) that carries the \
                 session cookie: the session's csrf_token (completeLogin needs the pre-session \
                 csrf_token from startLogin). Such requests must also send the web app's Origin. \
                 Missing or wrong: 403.",
            ))),
        );
    }
}

/// The full generated document: [`ApiDoc`] plus every registered route. Same value as
/// `GET /openapi.json`; used by the `dump-openapi` bin.
pub fn document() -> utoipa::openapi::OpenApi {
    crate::routes::documented().into_openapi()
}

#[utoipa::path(
    get,
    path = "/openapi.json",
    tag = "ops",
    operation_id = "getOpenApiDocument",
    responses(
        (status = 200, description = "The generated OpenAPI document.", body = Object),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn openapi_json(State(state): State<AppState>) -> ApiJson<utoipa::openapi::OpenApi> {
    ApiJson(state.openapi.as_ref().clone())
}
