//! The HTTP API server as a library, so integration tests drive the exact router `main` serves.

pub mod auth;
pub mod build_info;
pub mod config;
/// LOCAL DEMO ONLY: the synthetic demo users and roles of scripts/demo-up (T-0132).
pub mod demo;
pub mod error;
pub mod extract;
pub mod middleware;
pub mod openapi;
pub mod routes;
pub mod server;
pub mod throttle;

use axum::Router;
use db::Database;

/// The full application: all routes plus the shared middleware stack. `database` is the api's
/// `app_user` pool (it may be lazy: `/health` reports whether it answers).
pub fn build_router(database: Database) -> Router {
    middleware::apply(routes::router(database))
}

/// [`build_router`] with sign-in (Keycloak, ADR-0017) configured; `throttle` limits the anonymous
/// sign-in routes per source.
pub fn build_router_with_identity(
    database: Database,
    identity: std::sync::Arc<identity::Identity>,
    throttle: throttle::SignInThrottle,
) -> Router {
    middleware::apply(routes::router_with_identity(database, identity, throttle))
}

/// The full application as `main` serves it: sign-in when `identity` is given, field encryption
/// when `keyring` is given, the role-based permission check.
pub fn build_app(
    database: Database,
    identity: Option<std::sync::Arc<identity::Identity>>,
    throttle: throttle::SignInThrottle,
    keyring: Option<std::sync::Arc<secrets::Keyring>>,
) -> Router {
    middleware::apply(routes::finish_full(
        routes::documented(),
        database,
        std::sync::Arc::new(access::RoleAccess),
        identity,
        throttle,
        keyring,
    ))
}

/// [`build_app`] with uploaded files (T-0111): what `main` serves.
pub fn build_app_with_files(
    database: Database,
    identity: Option<std::sync::Arc<identity::Identity>>,
    throttle: throttle::SignInThrottle,
    keyring: Option<std::sync::Arc<secrets::Keyring>>,
    files: files::Files,
) -> Router {
    middleware::apply(routes::finish_with_files(
        routes::documented(),
        database,
        std::sync::Arc::new(access::RoleAccess),
        identity,
        throttle,
        keyring,
        files,
    ))
}

/// The modules that own records with files, as `main` registers them (T-0111). A file of any other
/// type of record is refused.
///
/// Who may send a request may also send its files before the request exists (T-0208).
pub fn file_owners(database: &Database) -> files::Owners {
    let approvals = approvals::Approvals::new(
        database.clone(),
        std::sync::Arc::new(people::directory::PeopleDirectory),
        std::sync::Arc::new(kernel::SystemClock),
    );
    files::Owners::none()
        .with(std::sync::Arc::new(payroll::entry_files::EntryFiles))
        // T-0244 S4: the payslip PDFs of a run made by a queued operation (who may open each one).
        .with(std::sync::Arc::new(payroll::payslip_files::PayslipFiles))
        .with(std::sync::Arc::new(approvals::request_files::RequestFiles(
            approvals.clone(),
        )))
        .with(std::sync::Arc::new(
            discipline::attachments::ViolationFiles(approvals),
        ))
        .with(std::sync::Arc::new(leave::paper::LeavePapers))
        .with(std::sync::Arc::new(custody::damage_files::DamageFiles))
        .with(std::sync::Arc::new(loans::paper::LoanPapers))
        .with(std::sync::Arc::new(loans::paper::LoanRequestFiles))
        .with(std::sync::Arc::new(loans::settlements::LoanSettlementFiles))
        // T-0290 S-G: what HR puts beside an addition, a deduction or a remark of a settlement.
        .with(std::sync::Arc::new(
            eos::settlement_remarks::PartFiles::Entry,
        ))
        .with(std::sync::Arc::new(
            eos::settlement_remarks::PartFiles::Remark,
        ))
        .with(std::sync::Arc::new(people::papers::ChangePapers))
        .with(std::sync::Arc::new(people::papers::EventPapers))
        // T-0264 S1: the papers a new hire uploads into his pre-hire space.
        .with(std::sync::Arc::new(people::prehire::papers::PrehirePapers))
        // T-0264 S2: the same papers once published into the employee file.
        .with(std::sync::Arc::new(people::prehire::papers::HirePapers))
        .with_unsent(&[
            approvals::REQUEST_SUBMIT,
            approvals::REQUEST_SUBMIT_ON_BEHALF,
            leave::REQUEST_SUBMIT,
            leave::REQUEST_SUBMIT_ON_BEHALF,
            loans::LOAN_REQUEST,
            loans::LOAN_REQUEST_ON_BEHALF,
            discipline::VIOLATION_RECORD,
            discipline::VIOLATION_REPORT,
        ])
}

/// [`build_router_with_access`] with the tenant keyring; for tests.
pub fn build_router_with_keyring(
    database: Database,
    access: std::sync::Arc<dyn access::AccessControl>,
    keyring: std::sync::Arc<secrets::Keyring>,
) -> Router {
    middleware::apply(routes::finish_full(
        routes::documented(),
        database,
        access,
        None,
        throttle::SignInThrottle::new(0),
        Some(keyring),
    ))
}

/// [`build_router`] with another permission check than the role-based default
/// ([`access::RoleAccess`]); for tests.
pub fn build_router_with_access(
    database: Database,
    access: std::sync::Arc<dyn access::AccessControl>,
) -> Router {
    middleware::apply(routes::router_with_access(database, access))
}
