//! All routes. Business modules add their routers here under `/v1/<module>` (repo-structure.md).
//!
//! A route can only be added with `.routes(routes!(handler))` on [`documented`]: `routes!` reads
//! the handler's `#[utoipa::path]`, so the route and its OpenAPI entry are one registration
//! (T-0031). Two guards keep it that way:
//! - clippy `disallowed-methods` forbids `Router::route` / `OpenApiRouter::route` and friends,
//!   and every `fallback` outside [`finish`] (a fallback is not wrapped by the runtime guard);
//! - at runtime, a matched route that is not in the document answers 500 and logs an error
//!   ([`finish`]), so any test that calls it fails.

pub mod alerts;
pub mod approvals;
pub mod audit;
pub mod auth;
pub mod company_tasks;
pub mod custody;
pub mod discipline;
pub mod eos;
pub mod eos_resignations;
pub mod exit_plans;
pub mod files;
pub mod health;
pub mod invitations;
pub mod leave;
pub mod letters;
pub mod loan_policy;
pub mod loan_types;
pub mod loans;
pub mod me;
pub mod me_devices;
pub mod me_punch;
pub mod memberships;
pub mod operations;
pub mod payroll;
pub mod payroll_attendance_items;
pub mod payroll_calculation_settings;
pub mod payroll_corrections;
pub mod payroll_holds;
pub mod payroll_hour_policies;
pub mod payroll_insurance;
pub mod payroll_late_joiners;
pub mod payroll_late_unpaid_leave;
pub mod payroll_limits;
pub mod payroll_month;
pub mod payroll_month_order;
pub mod payroll_open;
pub mod payroll_outside_payments;
pub mod payroll_pay_groups;
pub mod payroll_pay_items;
pub mod payroll_payments;
pub mod payroll_run_notes;
pub mod payroll_salary;
pub mod payroll_ticket_policy;
pub mod payroll_tickets;
pub mod payroll_transfers;
pub mod payroll_trip_policies;
pub mod payroll_trips;
pub mod people;
pub mod people_catalogues;
pub mod people_chart;
pub mod people_fields;
pub mod people_file;
pub mod people_file_update;
pub mod people_groups;
pub mod people_reviews;
pub mod people_structure;
pub mod people_views;
pub mod prehire;
pub mod privacy;
pub mod punch_places;
pub mod reports;
pub mod roles;
pub mod settings;
pub mod tasks;
pub mod tenancy;
pub mod time;
pub mod time_outside;
pub mod time_overtime;
pub mod time_policies;
pub mod time_roster_import;
pub mod today;

use std::collections::HashSet;
use std::sync::Arc;

use access::{AccessControl, Registry, RoleAccess};
use axum::Router;
use axum::extract::{MatchedPath, Request, State};
use axum::http::Method;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use db::Database;
use identity::Identity;
use kernel::AppError;
use secrets::Keyring;
use utoipa::OpenApi;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::error::{self, ApiError};
use crate::openapi::{self, ApiDoc};
use crate::throttle::SignInThrottle;

/// Shared state every handler can extract with `State<AppState>`.
#[derive(Clone)]
pub struct AppState {
    /// The generated OpenAPI document, built once from the registered routes.
    pub openapi: Arc<utoipa::openapi::OpenApi>,
    /// The api's connection pool (role `app_user`).
    pub database: Database,
    /// The permission check every service calls ([`RoleAccess`] in production).
    pub access: Arc<dyn AccessControl>,
    /// Every module's permission declarations ([`PERMISSION_REGISTRY`]).
    pub registry: Registry,
    /// Sign-in and sessions (ADR-0017). `None` = not configured: nobody can sign in.
    pub identity: Option<Arc<Identity>>,
    /// Per-source limit of the anonymous sign-in routes.
    pub sign_in_throttle: SignInThrottle,
    /// The tenant keyring (field encryption, ADR-0013). `None` = not configured: requests that
    /// read or write encrypted fields answer 500.
    pub keyring: Option<Arc<Keyring>>,
    /// Uploaded files (T-0111). Without storage, scanner and keyring it answers 503 on its own
    /// endpoints only.
    pub files: ::files::Files,
}

/// The permission declarations of every module the api serves. A new module adds its
/// `PERMISSIONS` here (and its codes to the catalog migration).
pub const PERMISSION_REGISTRY: Registry = Registry::new(&[
    access::PERMISSIONS,
    ::tenancy::PERMISSIONS,
    ::audit::PERMISSIONS,
    ::approvals::PERMISSIONS,
    ::people::PERMISSIONS,
    ::leave::PERMISSIONS,
    ::attendance::PERMISSIONS,
    ::payroll::PERMISSIONS,
    ::loans::PERMISSIONS,
    ::eos::PERMISSIONS,
    ::letters::PERMISSIONS,
    ::custody::PERMISSIONS,
    ::discipline::PERMISSIONS,
    ::today::PERMISSIONS,
    ::alerts::PERMISSIONS,
    ::selfservice::PERMISSIONS,
    ::reports::PERMISSIONS,
    ::tasks::PERMISSIONS,
    ::privacy::PERMISSIONS,
]);

/// Every route of the API, each registered together with its OpenAPI operation.
///
/// In groups: each `.routes(…)` of one chain takes its own stack in a debug build, and one chain of all
/// routes came close to the 2 MiB of a test thread (T-0170). `tests/routes.rs` fails by name when a group
/// gets too long again.
pub fn documented() -> OpenApiRouter<AppState> {
    let router = company_routes(OpenApiRouter::with_openapi(ApiDoc::openapi()));
    let router = people_routes(router);
    let router = people_file_routes(router);
    let router = people_field_routes(router);
    let router = time_routes(router);
    let router = payroll_routes(router);
    let router = payroll_run_routes(router);
    let router = benefit_routes(router);
    let router = custody_routes(router);
    let router = custody_damage_routes(router);
    let router = workplace_routes(router);
    let router = report_routes(router);
    let router = privacy_routes(router);
    task_routes(router)
}

fn company_routes(router: OpenApiRouter<AppState>) -> OpenApiRouter<AppState> {
    router
        .routes(routes!(health::health))
        .routes(routes!(openapi::openapi_json))
        .routes(routes!(
            tenancy::get_company_profile,
            tenancy::update_company_profile
        ))
        .routes(routes!(
            tenancy::list_legal_entities,
            tenancy::create_legal_entity
        ))
        .routes(routes!(
            tenancy::get_legal_entity,
            tenancy::update_legal_entity
        ))
        // T-0116 q788-2: the payroll IBAN of the WPS header, sealed.
        .routes(routes!(tenancy::set_legal_entity_payroll_iban))
        .routes(routes!(tenancy::get_settings, tenancy::update_settings))
        .routes(routes!(tenancy::list_feature_flags))
        .routes(routes!(settings::get_settings_hub))
        .routes(routes!(settings::get_settings_setup))
        .routes(routes!(audit::list_audit_events))
        .routes(routes!(roles::list_permissions))
        .routes(routes!(roles::list_roles, roles::create_role))
        .routes(routes!(roles::list_users))
        .routes(routes!(roles::assign_role))
        .routes(routes!(roles::unassign_role, roles::change_role_scope))
        .routes(routes!(
            roles::get_role,
            roles::update_role,
            roles::delete_role
        ))
        .routes(routes!(roles::replace_role_grants))
        .routes(routes!(roles::restore_role_defaults))
        .routes(routes!(roles::preview_role_assignment))
        .routes(routes!(roles::get_effective_permissions))
        .routes(routes!(roles::list_permission_holders))
        .routes(routes!(roles::export_permission_holders))
        .routes(routes!(
            memberships::list_invites,
            memberships::create_invite
        ))
        .routes(routes!(memberships::resend_invite))
        .routes(routes!(memberships::revoke_invite))
        .routes(routes!(memberships::deactivate_user))
        .routes(routes!(memberships::reactivate_user))
        .routes(routes!(auth::start_login))
        .routes(routes!(auth::complete_login))
        .routes(routes!(auth::start_invite_accept))
        .routes(routes!(auth::get_session))
        .routes(routes!(auth::switch_company))
        .routes(routes!(auth::logout))
        .routes(routes!(
            approvals::list_request_types,
            approvals::create_request_type
        ))
        .routes(routes!(
            approvals::get_request_type,
            approvals::update_request_type,
            approvals::delete_request_type
        ))
        .routes(routes!(approvals::list_available_request_types))
        .routes(routes!(
            approvals::get_request_form,
            approvals::update_request_form,
            approvals::discard_request_form_draft
        ))
        .routes(routes!(approvals::update_request_audience))
        .routes(routes!(approvals::preview_request_audience))
        .routes(routes!(approvals::update_request_after_approval))
        .routes(routes!(approvals::check_request_type_publish))
        .routes(routes!(approvals::publish_request_type))
        .routes(routes!(approvals::dry_run_request))
        .routes(routes!(approvals::list_condition_facts))
        .routes(routes!(approvals::list_chains, approvals::create_chain))
        .routes(routes!(approvals::update_chain, approvals::delete_chain))
        .routes(routes!(approvals::copy_chain))
        .routes(routes!(
            approvals::list_my_requests,
            approvals::submit_request
        ))
        .routes(routes!(approvals::count_my_requests))
        .routes(routes!(approvals::decide_requests))
        .routes(routes!(approvals::list_all_requests))
        .routes(routes!(approvals::count_all_requests))
        .routes(routes!(approvals::export_all_requests))
        .routes(routes!(approvals::get_request))
        .routes(routes!(approvals::remind_request))
        .routes(routes!(approvals::hand_over_request_step))
        .routes(routes!(approvals::decide_request_for))
        .routes(routes!(approvals::download_request_pdf))
        .routes(routes!(approvals::decide_request))
        .routes(routes!(approvals::cancel_request))
        .routes(routes!(approvals::resubmit_request))
        .routes(routes!(approvals::list_inbox))
        .routes(routes!(approvals::list_my_approvals))
        .routes(routes!(approvals::count_my_approvals))
        .routes(routes!(approvals::list_history))
        .routes(routes!(
            approvals::list_delegations,
            approvals::create_delegation
        ))
        .routes(routes!(approvals::revoke_delegation))
}

fn people_routes(router: OpenApiRouter<AppState>) -> OpenApiRouter<AppState> {
    router
        .routes(routes!(people::list_employees, people::create_employee))
        .routes(routes!(people::count_employees))
        .routes(routes!(people::get_employee, people::update_employee))
        .routes(routes!(people::deactivate_employee))
        .routes(routes!(people::link_employee_user))
        .routes(routes!(people::list_employment_events))
        .routes(routes!(people::notify_salary_change))
        .routes(routes!(people::list_documents, people::create_document))
        .routes(routes!(people::update_document, people::delete_document))
        .routes(routes!(people::list_expiring_documents))
        .routes(routes!(people::list_contracts, people::create_contract))
        .routes(routes!(people::update_contract))
        .routes(routes!(
            people::get_employee_payroll_details,
            people::update_employee_payroll_details
        ))
        // T-0116 s788-1: one whole account number, audited.
        .routes(routes!(people::reveal_employee_payroll_number))
        // T-0116 q818-1: one whole identity number, audited.
        .routes(routes!(people::reveal_employee_identity_number))
        .routes(routes!(people::reveal_identity_document_number))
        // T-0211 S1: contract end and probation end, decided by a person.
        .routes(routes!(
            people_reviews::get_contract_end_terms,
            people_reviews::set_contract_end_terms
        ))
        .routes(routes!(people_reviews::list_contract_reviews))
        .routes(routes!(people_reviews::record_contract_review_opinion))
        .routes(routes!(people_reviews::decide_contract_review))
        .routes(routes!(people::list_my_team))
        .routes(routes!(people::list_org_units, people::create_org_unit))
        .routes(routes!(
            people::get_org_unit,
            people::update_org_unit,
            people::delete_org_unit
        ))
        .routes(routes!(people::list_org_units_without_head))
        .routes(routes!(people::set_org_unit_head))
        .routes(routes!(people::list_positions, people::create_position))
        .routes(routes!(
            people::get_position,
            people::update_position,
            people::delete_position
        ))
        .routes(routes!(leave::list_leave_types, leave::create_leave_type))
        .routes(routes!(leave::create_leave_type_version))
        .routes(routes!(leave::list_holidays, leave::create_holiday))
        .routes(routes!(leave::update_holiday, leave::delete_holiday))
        .routes(routes!(leave::list_leave_balances))
        .routes(routes!(leave::adjust_leave_balance))
        .routes(routes!(
            leave::list_leave_entitlements,
            leave::create_leave_entitlement
        ))
        .routes(routes!(leave::update_leave_entitlement))
        .routes(routes!(
            leave::list_employee_leave_entitlements,
            leave::assign_employee_leave_entitlement
        ))
        .routes(routes!(
            leave::get_employee_leave_balance_year,
            leave::set_employee_leave_balance_year
        ))
        .routes(routes!(leave::correct_employee_leave_year_end))
        .routes(routes!(leave::preview_leave_entitlement_recalculation))
        .routes(routes!(leave::recalculate_leave_entitlements))
        .routes(routes!(leave::get_my_leave))
        .routes(routes!(leave::count_leave_days))
        .routes(routes!(leave::list_leave_calendar))
        .routes(routes!(
            leave::list_leave_requests,
            leave::submit_leave_request
        ))
        .routes(routes!(leave::get_leave_request))
        .routes(routes!(
            leave::preview_leave_cancellation,
            leave::cancel_approved_leave
        ))
        .routes(routes!(leave::list_leave_changes))
        .routes(routes!(leave::list_leave_not_back))
        .routes(routes!(
            leave::get_leave_changes,
            leave::submit_leave_change
        ))
        .routes(routes!(leave::preview_leave_change))
}

/// The company's own employee fields and their values (T-0238).
fn people_field_routes(router: OpenApiRouter<AppState>) -> OpenApiRouter<AppState> {
    router
        .routes(routes!(
            people_fields::list_custom_fields,
            people_fields::create_custom_field
        ))
        .routes(routes!(
            people_fields::update_custom_field,
            people_fields::delete_custom_field
        ))
        .routes(routes!(people_fields::restore_custom_field))
        .routes(routes!(
            people_fields::get_employee_custom_fields,
            people_fields::update_employee_custom_fields
        ))
        // T-0249 S1: the company's business units and grades.
        .routes(routes!(
            people_catalogues::list_business_units,
            people_catalogues::create_business_unit
        ))
        .routes(routes!(
            people_catalogues::update_business_unit,
            people_catalogues::delete_business_unit
        ))
        .routes(routes!(
            people_catalogues::list_grades,
            people_catalogues::create_grade
        ))
        .routes(routes!(
            people_catalogues::update_grade,
            people_catalogues::delete_grade
        ))
        // T-0249 S2: the company's areas above its work locations.
        .routes(routes!(
            people_catalogues::list_areas,
            people_catalogues::create_area
        ))
        .routes(routes!(
            people_catalogues::update_area,
            people_catalogues::delete_area
        ))
}

fn people_file_routes(router: OpenApiRouter<AppState>) -> OpenApiRouter<AppState> {
    router
        .routes(routes!(
            people_file::get_contact,
            people_file::update_contact
        ))
        .routes(routes!(people_file::get_home, people_file::update_home))
        .routes(routes!(
            people_file::list_emergency_contacts,
            people_file::create_emergency_contact
        ))
        .routes(routes!(
            people_file::update_emergency_contact,
            people_file::delete_emergency_contact
        ))
        .routes(routes!(
            people_file::list_dependants,
            people_file::create_dependant
        ))
        .routes(routes!(
            people_file::update_dependant,
            people_file::delete_dependant
        ))
        .routes(routes!(
            people_file::list_qualifications,
            people_file::create_qualification
        ))
        .routes(routes!(
            people_file::update_qualification,
            people_file::delete_qualification
        ))
        .routes(routes!(
            people_file::list_work_locations,
            people_file::create_work_location
        ))
        .routes(routes!(people_file::update_work_location))
        .routes(routes!(people_file::set_work_location_head))
        // T-0242: the geofence of a work location.
        .routes(routes!(
            people_file::set_work_location_fence,
            people_file::clear_work_location_fence
        ))
        // T-0263: the structure overview, its gaps and assigning in place.
        .routes(routes!(people_structure::get_structure_overview))
        .routes(routes!(people_structure::list_structure_gap))
        .routes(routes!(people_structure::assign_structure))
        // T-0263 S2: the people chart, level by level.
        .routes(routes!(people_chart::list_chart_top))
        .routes(routes!(people_chart::get_chart_person))
        .routes(routes!(people_chart::list_chart_reports))
        // T-0239: saved views of the employee list.
        .routes(routes!(
            people_views::list_employee_views,
            people_views::create_employee_view
        ))
        .routes(routes!(
            people_views::update_employee_view,
            people_views::delete_employee_view
        ))
        // T-0172: employee groups.
        .routes(routes!(
            people_groups::list_employee_groups,
            people_groups::create_employee_group
        ))
        .routes(routes!(people_groups::preview_employee_group))
        .routes(routes!(
            people_groups::get_employee_group,
            people_groups::update_employee_group,
            people_groups::delete_employee_group
        ))
        .routes(routes!(people_groups::list_employee_group_members))
        .routes(routes!(people_groups::list_employee_group_uses))
        .routes(routes!(
            people_file::list_employee_changes,
            people_file::create_employment_change
        ))
        .routes(routes!(people_file::cancel_employment_change))
        .routes(routes!(people_file::list_employment_changes))
        .routes(routes!(
            people_file::list_employee_drafts,
            people_file::create_employee_draft
        ))
        .routes(routes!(
            people_file::get_employee_draft,
            people_file::update_employee_draft,
            people_file::delete_employee_draft
        ))
        .routes(routes!(people_file::finish_employee_draft))
        // T-0264 S1: the new hire fills his own file (HR side per draft, the company's form, his side).
        .routes(routes!(
            prehire::get_prehire_form,
            prehire::update_prehire_form
        ))
        .routes(routes!(prehire::get_prehire_status))
        .routes(routes!(prehire::invite_prehire))
        .routes(routes!(prehire::resend_prehire_invite))
        .routes(routes!(prehire::cancel_prehire))
        // T-0264 S2: HR's review of a sent file, and the papers an employee brought.
        .routes(routes!(prehire::get_prehire_review))
        .routes(routes!(prehire::decide_prehire_section))
        .routes(routes!(prehire::return_prehire))
        .routes(routes!(prehire::publish_prehire))
        .routes(routes!(prehire::list_employee_hire_papers))
        .routes(routes!(prehire::get_own_prehire))
        .routes(routes!(prehire::accept_own_prehire_privacy))
        .routes(routes!(prehire::save_own_prehire))
        .routes(routes!(prehire::submit_own_prehire))
        // T-0264 S4: the invitation tracker (people by invitation state, bulk send / re-send / cancel).
        .routes(routes!(invitations::list_invitations))
        .routes(routes!(invitations::count_invitations))
        .routes(routes!(invitations::send_invitations))
        .routes(routes!(invitations::resend_invitations))
        .routes(routes!(invitations::cancel_invitations))
}

fn time_routes(router: OpenApiRouter<AppState>) -> OpenApiRouter<AppState> {
    router
        .routes(routes!(time::list_shifts, time::create_shift))
        .routes(routes!(time::update_shift))
        .routes(routes!(
            time::list_shift_assignments,
            time::create_shift_assignment
        ))
        .routes(routes!(time::delete_shift_assignment))
        .routes(routes!(time::list_punches, time::create_punch))
        .routes(routes!(time::import_punches))
        .routes(routes!(time_outside::list_outside_punches))
        .routes(routes!(
            time_outside::accept_outside_punch,
            time_outside::unaccept_outside_punch
        ))
        .routes(routes!(time::get_employee_attendance))
        .routes(routes!(time::get_attendance_summary))
        .routes(routes!(time::list_time_sheets))
        .routes(routes!(time::get_time_sheet))
        .routes(routes!(time::list_time_sheet_employees))
        .routes(routes!(time::list_time_sheet_items))
        .routes(routes!(time::decide_time_sheet_items))
        .routes(routes!(time::undo_time_sheet_decision))
        .routes(routes!(
            time::exclude_from_time_sheet,
            time::include_in_time_sheet
        ))
        .routes(routes!(time::give_time_sheet_opinion))
        .routes(routes!(time::review_time_sheet_team))
        .routes(routes!(time::list_time_sheet_board))
        .routes(routes!(time::act_on_time_sheet_board))
        .routes(routes!(
            time::get_time_sheet_ready_days,
            time::mark_time_sheet_ready_days,
            time::clear_time_sheet_ready_days
        ))
        .routes(routes!(time::confirm_time_sheet))
        .routes(routes!(time::reopen_time_sheet))
        .routes(routes!(time::get_time_sheet_history))
        .routes(routes!(time::download_time_sheet_pdf))
        .routes(routes!(time::download_time_sheet_xlsx))
        .routes(routes!(time::list_time_sheet_differences))
        .routes(routes!(time::get_time_sheet_difference))
        .routes(routes!(time::decide_time_sheet_difference))
        .routes(routes!(time::move_time_sheet_difference))
        .routes(routes!(
            time::list_attendance_corrections,
            time::submit_attendance_correction
        ))
        .routes(routes!(time::get_attendance_correction))
        .routes(routes!(
            time::list_short_absences,
            time::submit_short_absence
        ))
        .routes(routes!(time::preview_short_absence))
        .routes(routes!(time::get_short_absence))
        .routes(routes!(time::withdraw_short_absence))
        .routes(routes!(
            time_overtime::list_overtime_requests,
            time_overtime::submit_overtime_request
        ))
        .routes(routes!(time_overtime::preview_overtime_request))
        .routes(routes!(time_overtime::get_overtime_request))
        .routes(routes!(time_overtime::withdraw_overtime_request))
        .routes(routes!(
            time_policies::list_time_policies,
            time_policies::create_time_policy
        ))
        .routes(routes!(time_policies::order_time_policies))
        .routes(routes!(time_policies::preview_time_policy_conflicts))
        .routes(routes!(time_policies::get_effective_time_policies))
        .routes(routes!(
            time_policies::get_time_policy,
            time_policies::update_time_policy,
            time_policies::delete_time_policy
        ))
        // T-0242: location groups, an employee's own location policy and the effective one.
        .routes(routes!(
            punch_places::list_punch_location_groups,
            punch_places::create_punch_location_group
        ))
        .routes(routes!(
            punch_places::get_punch_location_group,
            punch_places::update_punch_location_group,
            punch_places::delete_punch_location_group
        ))
        .routes(routes!(
            punch_places::set_employee_punch_policy,
            punch_places::clear_employee_punch_policy
        ))
        .routes(routes!(punch_places::get_effective_punch_policy))
        .routes(routes!(time::list_work_patterns, time::create_work_pattern))
        .routes(routes!(time::get_work_pattern, time::update_work_pattern))
        .routes(routes!(time::deactivate_work_pattern))
        .routes(routes!(time::activate_work_pattern))
        .routes(routes!(time::get_roster))
        .routes(routes!(time::export_roster))
        .routes(routes!(time::create_roster_changes))
        .routes(routes!(time::delete_roster_change))
        .routes(routes!(time::discard_roster_drafts))
        .routes(routes!(time::preview_roster_publish))
        .routes(routes!(time::publish_roster))
        .routes(routes!(time::unpublish_roster))
        .routes(routes!(time_roster_import::download_roster_import_template))
        .routes(routes!(time_roster_import::import_roster_file))
        .routes(routes!(time_roster_import::download_rejected_roster_rows))
        .routes(routes!(
            time::list_employee_rules,
            time::create_employee_rule
        ))
        .routes(routes!(time::create_employee_rules))
        .routes(routes!(time::end_employee_rules))
        .routes(routes!(
            time::update_employee_rule,
            time::delete_employee_rule
        ))
}

fn payroll_routes(router: OpenApiRouter<AppState>) -> OpenApiRouter<AppState> {
    router
        .routes(routes!(
            payroll::get_employee_pay,
            payroll::create_pay_component
        ))
        .routes(routes!(payroll::get_employee_pay_history))
        .routes(routes!(payroll_salary::get_employee_salary))
        .routes(routes!(payroll_salary::change_employee_salary))
        .routes(routes!(payroll_salary::preview_employee_salary_change))
        .routes(routes!(payroll::delete_pay_component))
        .routes(routes!(payroll::suggest_payroll_entry_names))
        .routes(routes!(payroll::list_company_entry_names))
        .routes(routes!(payroll::update_company_entry_name))
        .routes(routes!(
            payroll_pay_items::list_pay_items,
            payroll_pay_items::create_pay_item
        ))
        .routes(routes!(
            payroll_pay_items::update_pay_item,
            payroll_pay_items::delete_pay_item
        ))
        .routes(routes!(payroll_pay_items::restore_pay_item))
        .routes(routes!(
            payroll_ticket_policy::get_ticket_policy,
            payroll_ticket_policy::set_ticket_policy
        ))
        .routes(routes!(payroll_ticket_policy::set_ticket_cost))
        .routes(routes!(
            payroll_trip_policies::list_trip_policies,
            payroll_trip_policies::create_trip_policy
        ))
        .routes(routes!(payroll_trip_policies::list_trip_policy_candidates))
        .routes(routes!(
            payroll_hour_policies::list_hour_policies,
            payroll_hour_policies::create_hour_policy
        ))
        .routes(routes!(payroll_hour_policies::list_hour_policy_employees))
        .routes(routes!(
            payroll_hour_policies::replace_hour_policy,
            payroll_hour_policies::delete_hour_policy
        ))
        .routes(routes!(
            payroll_trip_policies::get_trip_policy,
            payroll_trip_policies::replace_trip_policy,
            payroll_trip_policies::delete_trip_policy
        ))
        .routes(routes!(
            payroll_trip_policies::list_trip_cities,
            payroll_trip_policies::create_trip_city
        ))
        .routes(routes!(
            payroll_trips::list_payroll_trips,
            payroll_trips::submit_payroll_trip
        ))
        .routes(routes!(payroll_trips::get_payroll_trip_form))
        .routes(routes!(payroll_trips::get_payroll_trip))
        .routes(routes!(payroll_trips::set_payroll_trip_amount))
        .routes(routes!(payroll_trips::withdraw_payroll_trip))
        .routes(routes!(
            payroll_tickets::list_payroll_tickets,
            payroll_tickets::submit_payroll_ticket
        ))
        .routes(routes!(payroll_tickets::get_payroll_ticket_form))
        .routes(routes!(payroll_tickets::get_payroll_ticket))
        .routes(routes!(payroll_tickets::withdraw_payroll_ticket))
        .routes(routes!(
            payroll_pay_items::get_pay_item_setting,
            payroll_pay_items::set_pay_item_setting
        ))
        .routes(routes!(payroll_pay_items::list_formula_variables))
        .routes(routes!(payroll_pay_items::check_pay_item_formula))
        .routes(routes!(payroll_attendance_items::list_attendance_items))
        .routes(routes!(payroll_attendance_items::set_attendance_item))
        .routes(routes!(
            payroll_attendance_items::check_attendance_item_base
        ))
        .routes(routes!(
            payroll::preview_company_entry_name_join,
            payroll::join_company_entry_names
        ))
        .routes(routes!(payroll::list_gosi_rates, payroll::create_gosi_rate))
        .routes(routes!(payroll_insurance::list_insurance_people))
        .routes(routes!(payroll_insurance::export_insurance_people))
        .routes(routes!(
            payroll::list_payroll_runs,
            payroll::create_payroll_run
        ))
        .routes(routes!(payroll::create_trial_payroll_run))
        .routes(routes!(
            payroll_pay_groups::list_pay_groups,
            payroll_pay_groups::create_pay_group
        ))
        .routes(routes!(payroll_pay_groups::update_pay_group))
        .routes(routes!(
            payroll_pay_groups::list_pay_group_members,
            payroll_pay_groups::place_pay_group_member
        ))
        .routes(routes!(payroll_pay_groups::list_pay_group_candidates))
        .routes(routes!(
            payroll_pay_groups::get_pay_group_settings,
            payroll_pay_groups::set_pay_group_settings
        ))
        .routes(routes!(payroll_pay_groups::preview_pay_group_cutoff))
        .routes(routes!(payroll_pay_groups::set_pay_group_window))
        .routes(routes!(payroll_pay_groups::create_pay_group_run))
        .routes(routes!(payroll_pay_groups::get_pay_group_people))
        .routes(routes!(payroll_pay_groups::set_pay_group_approval))
        .routes(routes!(payroll_pay_groups::set_pay_group_managers))
        .routes(routes!(
            payroll_pay_groups::set_pay_group_attendance_reviewer
        ))
        .routes(routes!(payroll_pay_groups::list_my_pay_groups))
        .routes(routes!(
            payroll_calculation_settings::get_payroll_calculation_settings,
            payroll_calculation_settings::set_payroll_calculation_settings
        ))
        .routes(routes!(
            payroll_calculation_settings::preview_payroll_calculation_settings
        ))
        .routes(routes!(
            payroll_calculation_settings::get_pay_group_calculation_settings,
            payroll_calculation_settings::set_pay_group_calculation_settings
        ))
        .routes(routes!(payroll_month::get_payroll_month_check))
        .routes(routes!(payroll_month::get_payroll_month_overview))
        .routes(routes!(payroll_month::get_payroll_month_state))
        .routes(routes!(payroll_month::get_payroll_months_of_employee))
        .routes(routes!(payroll_month::list_payroll_run_added_people))
        .routes(routes!(payroll_month::list_payroll_run_activity))
        .routes(routes!(payroll_month::get_payroll_run_attendance))
        .routes(routes!(payroll_month::remind_payroll_run_attendance))
        .routes(routes!(payroll_limits::list_payroll_sending_stops))
        .routes(routes!(
            payroll_limits::record_attendance_difference_consent
        ))
        .routes(routes!(
            payroll_limits::list_court_decisions,
            payroll_limits::create_court_decision
        ))
        .routes(routes!(payroll_limits::end_court_decision))
}

/// What is done with one run, its payslips and its payments. Apart from [`payroll_routes`]: one group is one chain of calls, and its
/// length is what the stack has to hold.
fn payroll_run_routes(router: OpenApiRouter<AppState>) -> OpenApiRouter<AppState> {
    router
        .routes(routes!(
            payroll::get_payroll_run,
            payroll::delete_payroll_run
        ))
        .routes(routes!(payroll::preview_payroll_run_deletion))
        .routes(routes!(payroll_month_order::skip_payroll_run))
        .routes(routes!(payroll_month_order::unskip_payroll_run))
        .routes(routes!(payroll_month_order::get_payroll_run_skip_items))
        .routes(routes!(payroll_month_order::close_payroll_skip_item))
        .routes(routes!(
            payroll::list_payroll_entries,
            payroll::create_payroll_entry
        ))
        .routes(routes!(payroll::create_payroll_entries))
        .routes(routes!(payroll::get_payroll_entry_history))
        .routes(routes!(
            payroll_run_notes::list_payroll_run_notes,
            payroll_run_notes::create_payroll_run_note
        ))
        .routes(routes!(
            payroll_run_notes::update_payroll_run_note,
            payroll_run_notes::delete_payroll_run_note
        ))
        .routes(routes!(payroll_run_notes::download_payroll_run_notes))
        .routes(routes!(payroll_run_notes::download_payroll_run_notes_pdf))
        .routes(routes!(
            payroll::delete_payroll_entry,
            payroll::update_payroll_entry
        ))
        .routes(routes!(payroll::download_payroll_entry_template))
        .routes(routes!(payroll::check_payroll_entry_file))
        .routes(routes!(payroll::save_payroll_entry_file))
        .routes(routes!(
            payroll::download_refused_payroll_entries,
            payroll::list_refused_payroll_entries
        ))
        .routes(routes!(payroll::calculate_payroll_run))
        .routes(routes!(payroll::review_payroll_run))
        .routes(routes!(payroll::lock_payroll_run))
        .routes(routes!(payroll::reopen_payroll_run))
        .routes(routes!(payroll::list_reopened_payslips))
        // T-0244 S4: the queued form of calculate / review / lock is read here.
        .routes(routes!(operations::get_async_operation))
        .routes(routes!(operations::list_async_operation_files))
        .routes(routes!(payroll::list_payslips))
        .routes(routes!(payroll::get_payslip))
        .routes(routes!(
            payroll_corrections::list_payslip_corrections,
            payroll_corrections::create_payslip_correction
        ))
        .routes(routes!(payroll_corrections::preview_payslip_correction))
        .routes(routes!(payroll_corrections::list_open_payslip_corrections))
        .routes(routes!(payroll_corrections::list_underpaid_sick_leave))
        .routes(routes!(payroll_corrections::cancel_payslip_correction))
        .routes(routes!(
            payroll_corrections::download_payslip_correction_pdf
        ))
        .routes(routes!(payroll::download_payslip_pdf))
        .routes(routes!(payroll::create_payslips_pdf))
        .routes(routes!(payroll::create_payroll_run_table))
        .routes(routes!(payroll::create_payroll_run_table_pdf))
        .routes(routes!(payroll::get_payroll_run_columns))
        .routes(routes!(payroll::get_payroll_comparison))
        .routes(routes!(payroll::get_payroll_run_summary))
        .routes(routes!(payroll::download_payroll_run_summary_pdf))
        .routes(routes!(payroll::export_wps_file))
        .routes(routes!(payroll::get_payroll_mudad_check))
        .routes(routes!(payroll_payments::list_run_payments))
        .routes(routes!(payroll_payments::record_run_payments))
        .routes(routes!(payroll_payments::undo_run_payments))
        .routes(routes!(payroll_payments::record_signed_salary_sheet))
        .routes(routes!(payroll_payments::undo_signed_salary_sheet))
        .routes(routes!(payroll_payments::carry_run_salaries))
        .routes(routes!(payroll_payments::undo_carried_run_salaries))
        .routes(routes!(payroll_payments::list_carried_salaries))
        .routes(routes!(payroll_payments::get_payslip_payment_history))
        .routes(routes!(payroll_outside_payments::list_outside_payments))
        .routes(routes!(payroll_outside_payments::record_outside_payments))
        .routes(routes!(
            payroll_outside_payments::take_back_outside_payments
        ))
        .routes(routes!(payroll_transfers::get_run_payment_blocks))
        .routes(routes!(payroll_transfers::export_run_payment_block))
        .routes(routes!(payroll_transfers::create_payroll_transfer))
        .routes(routes!(payroll_transfers::list_payroll_transfers))
        .routes(routes!(
            payroll_transfers::get_payroll_transfer,
            payroll_transfers::change_payroll_transfer_day
        ))
        .routes(routes!(payroll_transfers::cancel_payroll_transfer))
        .routes(routes!(payroll_transfers::pay_payroll_transfer))
        .routes(routes!(payroll_salary::list_raises_without_past_pay))
        .routes(routes!(payroll_late_joiners::list_payroll_late_joiners))
        .routes(routes!(payroll_late_joiners::decide_payroll_late_joiner))
        .routes(routes!(payroll_late_joiners::take_back_payroll_late_joiner))
        .routes(routes!(payroll_late_unpaid_leave::list_late_unpaid_leave))
        .routes(routes!(
            payroll_late_unpaid_leave::leave_late_unpaid_leave,
            payroll_late_unpaid_leave::take_back_left_unpaid_leave
        ))
        .routes(routes!(payroll_open::list_open_attendance_differences))
        .routes(routes!(payroll_open::list_open_salaries))
        .routes(routes!(payroll_holds::list_payroll_run_exclusions))
        .routes(routes!(
            payroll_holds::list_salary_holds,
            payroll_holds::create_salary_hold
        ))
        .routes(routes!(payroll_holds::release_salary_hold))
        .routes(routes!(payroll_holds::preview_salary_hold_release))
}

fn benefit_routes(router: OpenApiRouter<AppState>) -> OpenApiRouter<AppState> {
    router
        .routes(routes!(loans::list_loans, loans::request_loan))
        .routes(routes!(loans::get_loan))
        .routes(routes!(loans::settle_loan_early))
        .routes(routes!(loans::preview_loan))
        .routes(routes!(loans::get_loan_summary))
        .routes(routes!(
            loan_types::list_loan_types,
            loan_types::create_loan_type
        ))
        .routes(routes!(
            loan_types::update_loan_type,
            loan_types::delete_loan_type
        ))
        .routes(routes!(loan_types::set_legal_entity_loan_type))
        .routes(routes!(loan_policy::get_loan_policy))
        .routes(routes!(loan_policy::list_loan_policy_entities))
        .routes(routes!(loan_policy::set_legal_entity_loan_policy))
        .routes(routes!(loans::list_loans_missing_consent))
        .routes(routes!(loans::disburse_loan))
        .routes(routes!(loans::correct_loan_disbursement))
        .routes(routes!(loans::change_loan_payout_way))
        .routes(routes!(loans::postpone_loan_installments))
        .routes(routes!(loans::skip_loan_month))
        .routes(routes!(loans::undo_skipped_loan_month))
        .routes(routes!(loans::change_loan_month_amount))
        .routes(routes!(loans::reschedule_loan))
        .routes(routes!(loans::preview_loan_reschedule))
        .routes(routes!(loans::cancel_loan))
        .routes(routes!(loans::get_loan_consent, loans::answer_loan_consent))
        .routes(routes!(loans::ask_loan_consent))
        .routes(routes!(
            loans::list_loan_change_requests,
            loans::request_loan_change
        ))
        .routes(routes!(loans::close_loan_change_request))
        .routes(routes!(loans::withdraw_loan_change_request))
        .routes(routes!(loans::get_loan_timeline))
        .routes(routes!(loans::forgive_loan))
        .routes(routes!(loans::add_to_loan))
        .routes(routes!(loans::list_loan_settlements))
        .routes(routes!(loans::download_loan_statement_pdf))
        .routes(routes!(eos::list_eos_rules, eos::create_eos_rules_version))
        .routes(routes!(
            eos::list_eos_settlements,
            eos::create_eos_settlement
        ))
        .routes(routes!(eos::export_eos_settlements))
        .routes(routes!(eos::get_eos_settlement))
        .routes(routes!(
            eos::get_settlement_settings,
            eos::set_settlement_settings
        ))
        .routes(routes!(eos::set_group_leave_pay))
        // T-0290 S-B: the formulas of a pay group.
        .routes(routes!(eos::get_settlement_formulas))
        .routes(routes!(eos::create_settlement_formula_version))
        .routes(routes!(eos::preview_settlement_formula))
        .routes(routes!(eos::recalculate_eos_settlement))
        .routes(routes!(eos::resolve_eos_settlement_custody))
        .routes(routes!(eos::resolve_eos_settlement_exit_lines))
        // T-0290 S-G: what somebody puts into a draft by hand.
        .routes(routes!(eos::list_eos_settlement_items))
        .routes(routes!(eos::add_eos_settlement_entry))
        .routes(routes!(eos::add_eos_settlement_requests))
        .routes(routes!(
            eos::change_eos_settlement_entry,
            eos::delete_eos_settlement_entry
        ))
        .routes(routes!(
            eos::get_eos_settlement_amount_history,
            eos::set_eos_settlement_amount
        ))
        // T-0290 S-SHEET: the last days of a leaver, reviewed.
        .routes(routes!(
            eos::get_eos_settlement_attendance,
            eos::ask_eos_settlement_attendance
        ))
        .routes(routes!(eos::confirm_eos_settlement_attendance))
        .routes(routes!(eos::dismiss_eos_settlement_attendance))
        .routes(routes!(eos::hand_over_eos_settlement_attendance))
        .routes(routes!(eos::answer_eos_settlement_month))
        .routes(routes!(eos::choose_eos_settlement_difference))
        .routes(routes!(eos::decide_eos_settlement_salary_month))
        .routes(routes!(eos::add_eos_settlement_remark))
        .routes(routes!(
            eos::change_eos_settlement_remark,
            eos::delete_eos_settlement_remark
        ))
        .routes(routes!(eos::record_eos_settlement_payment))
        .routes(routes!(eos::reverse_eos_settlement_payment))
        .routes(routes!(eos::submit_eos_settlement))
        .routes(routes!(eos::cancel_eos_settlement))
        .routes(routes!(eos::get_eos_settlement_document))
        // T-0152: exit cases.
        .routes(routes!(eos::list_exit_cases, eos::create_exit_case))
        .routes(routes!(eos::get_exit_case, eos::update_exit_case))
        .routes(routes!(eos::confirm_exit_case))
        .routes(routes!(eos::cancel_exit_case))
        .routes(routes!(eos::close_exit_case))
        .routes(routes!(eos::get_employee_exit_case))
        // T-0257 slice 1: resignation requests.
        .routes(routes!(
            eos_resignations::list_my_resignation_requests,
            eos_resignations::create_my_resignation_request
        ))
        .routes(routes!(eos_resignations::withdraw_my_resignation_request))
        .routes(routes!(eos_resignations::get_resignation_settings))
        .routes(routes!(eos_resignations::list_resignation_requests))
        .routes(routes!(eos_resignations::get_resignation_request))
        .routes(routes!(letters::list_letters, letters::request_letter))
        .routes(routes!(letters::list_letter_templates))
        .routes(routes!(letters::update_letter_template))
        .routes(routes!(
            letters::list_letter_kinds,
            letters::create_letter_kind
        ))
        .routes(routes!(letters::update_letter_kind))
        .routes(routes!(letters::save_letter_kind_template))
        .routes(routes!(letters::list_letter_kind_template_versions))
        .routes(routes!(letters::list_letter_placeholders))
        .routes(routes!(letters::preview_letter_template))
        .routes(routes!(letters::list_requestable_letter_kinds))
        .routes(routes!(
            letters::get_letter_numbering,
            letters::update_letter_numbering
        ))
        .routes(routes!(letters::verify_letter))
        .routes(routes!(letters::get_letter))
        .routes(routes!(letters::download_letter_pdf))
        .routes(routes!(letters::revoke_letter))
        .routes(routes!(letters::reissue_letter))
        .routes(routes!(files::list_files, files::register_file))
        .routes(routes!(files::get_file, files::remove_file))
        .routes(routes!(files::upload_file_content))
        .routes(routes!(files::check_file_again))
        .routes(routes!(files::create_file_link))
        .routes(routes!(files::open_file_link))
}

fn custody_routes(router: OpenApiRouter<AppState>) -> OpenApiRouter<AppState> {
    router
        .routes(routes!(
            custody::list_custody_assets,
            custody::create_custody_asset
        ))
        .routes(routes!(
            custody::get_custody_asset,
            custody::update_custody_asset
        ))
        .routes(routes!(custody::retire_custody_asset))
        .routes(routes!(
            custody::list_custody_assignments,
            custody::assign_custody
        ))
        .routes(routes!(custody::get_custody_assignment))
        .routes(routes!(custody::acknowledge_custody))
        .routes(routes!(custody::return_custody))
        .routes(routes!(custody::set_custody_asset_maintenance))
        .routes(routes!(custody::dispute_custody))
        .routes(routes!(custody::correct_custody_handover))
        .routes(routes!(custody::cancel_custody_handover))
        .routes(routes!(custody::set_custody_expected_return))
        .routes(routes!(custody::transfer_custody))
        .routes(routes!(custody::download_custody_receipt_pdf))
        .routes(routes!(custody::get_custody_clearance))
        .routes(routes!(custody::download_custody_clearance_pdf))
        .routes(routes!(custody::get_custody_summary))
        .routes(routes!(
            custody::list_custody_types,
            custody::create_custody_type
        ))
        .routes(routes!(custody::update_custody_type))
        .routes(routes!(
            custody::get_custody_undertaking,
            custody::update_custody_undertaking
        ))
        .routes(routes!(
            custody::list_custody_requests,
            custody::create_custody_request
        ))
        .routes(routes!(custody::get_custody_request))
        .routes(routes!(custody::cancel_custody_request))
}

fn custody_damage_routes(router: OpenApiRouter<AppState>) -> OpenApiRouter<AppState> {
    router
        .routes(routes!(custody::list_custody_undertakings))
        .routes(routes!(custody::get_custody_undertaking_version))
        .routes(routes!(
            custody::list_custody_damage_cases,
            custody::open_custody_damage_case
        ))
        .routes(routes!(
            custody::get_custody_damage_case,
            custody::update_custody_damage_case
        ))
        .routes(routes!(custody::decide_custody_damage_case))
        .routes(routes!(custody::open_custody_charge))
        .routes(routes!(custody::record_custody_charge_told))
        .routes(routes!(custody::object_to_custody_charge))
        .routes(routes!(custody::withdraw_custody_objection))
        .routes(routes!(custody::answer_custody_objection))
        .routes(routes!(custody::waive_custody_charge))
        .routes(routes!(custody::record_custody_payment))
}

/// Legal holds on kept personal data (T-0242 S4).
fn privacy_routes(router: OpenApiRouter<AppState>) -> OpenApiRouter<AppState> {
    router
        .routes(routes!(
            privacy::list_legal_holds,
            privacy::place_legal_hold
        ))
        .routes(routes!(privacy::get_legal_hold))
        .routes(routes!(privacy::lift_legal_hold))
        // T-0242 slice 2: the employee's own check-in / check-out and HR's read of a kept position.
        .routes(routes!(me_punch::get_my_punch_status))
        .routes(routes!(me_punch::create_my_punch))
        .routes(routes!(me_punch::acknowledge_my_privacy_notice))
        .routes(routes!(
            me_punch::get_my_punch_reminders,
            me_punch::update_my_punch_reminders
        ))
        .routes(routes!(me_punch::get_punch_position))
        // T-0242 slice 3: the employee's own phones and binding requests, HR's list and release.
        .routes(routes!(me_devices::get_my_devices))
        .routes(routes!(me_devices::create_my_device_binding_request))
        .routes(routes!(me_devices::withdraw_my_device_binding_request))
        .routes(routes!(me_devices::list_employee_devices))
        .routes(routes!(me_devices::release_employee_device))
}

fn workplace_routes(router: OpenApiRouter<AppState>) -> OpenApiRouter<AppState> {
    router
        .routes(routes!(
            discipline::list_violation_types,
            discipline::create_violation_type
        ))
        .routes(routes!(
            discipline::update_violation_type,
            discipline::delete_violation_type
        ))
        .routes(routes!(discipline::reset_violation_type))
        .routes(routes!(discipline::switch_violation_type))
        .routes(routes!(
            discipline::list_violation_categories,
            discipline::create_violation_category
        ))
        .routes(routes!(
            discipline::update_violation_category,
            discipline::delete_violation_category
        ))
        .routes(routes!(
            discipline::list_violation_severities,
            discipline::create_violation_severity
        ))
        .routes(routes!(discipline::update_violation_severity))
        .routes(routes!(discipline::preview_penalty))
        .routes(routes!(
            discipline::list_violations,
            discipline::record_violation
        ))
        .routes(routes!(discipline::get_violation))
        .routes(routes!(discipline::get_violation_timeline))
        .routes(routes!(discipline::tell_violation))
        .routes(routes!(discipline::exempt_violation))
        .routes(routes!(discipline::list_violation_log))
        .routes(routes!(discipline::get_violation_log_entry))
        .routes(routes!(
            discipline::list_violation_reports,
            discipline::create_violation_report
        ))
        .routes(routes!(
            discipline::get_violation_report,
            discipline::update_violation_report
        ))
        .routes(routes!(discipline::list_objections))
        .routes(routes!(discipline::get_objection))
        .routes(routes!(discipline::decide_objection))
        .routes(routes!(today::get_employee_overview))
        .routes(routes!(today::get_today_summary))
        .routes(routes!(today::list_today_documents))
        .routes(routes!(today::list_today_contracts))
        .routes(routes!(today::list_today_absences))
        .routes(routes!(today::list_today_people_events))
        .routes(routes!(today::get_today_headcount))
        .routes(routes!(today::list_today_alerts))
        .routes(routes!(today::mark_today_alert_read))
        .routes(routes!(today::dismiss_today_alert))
        .routes(routes!(alerts::list_my_notifications))
        .routes(routes!(alerts::get_my_unread_notification_count))
        .routes(routes!(alerts::mark_my_notification_read))
        .routes(routes!(alerts::mark_all_my_notifications_read))
        .routes(routes!(
            alerts::get_alert_settings,
            alerts::update_alert_settings
        ))
        .routes(routes!(
            alerts::get_email_settings,
            alerts::update_email_settings
        ))
        .routes(routes!(alerts::send_email_test))
        .routes(routes!(alerts::list_email_log))
        .routes(routes!(alerts::resend_email))
        .routes(routes!(alerts::get_email_summary))
        .routes(routes!(
            alerts::list_email_suppressions,
            alerts::suppress_email_member
        ))
        .routes(routes!(alerts::clear_email_suppression))
        .routes(routes!(
            alerts::get_my_email_preferences,
            alerts::update_my_email_preferences
        ))
        .routes(routes!(me::get_my_attendance_month))
        .routes(routes!(me::get_my_schedule))
        .routes(routes!(me::get_my_summary))
        .routes(routes!(me::list_my_payslips))
        .routes(routes!(me::get_my_payslip))
        .routes(routes!(me::answer_my_salary_receipt))
        .routes(routes!(me::download_my_payslip_pdf))
        .routes(routes!(me::list_my_violations))
        .routes(routes!(me::get_my_violation))
        .routes(routes!(me::submit_my_violation_statement))
        .routes(routes!(me::acknowledge_my_violation))
        .routes(routes!(me::file_my_objection))
        .routes(routes!(me::withdraw_my_objection))
        .routes(routes!(me::get_my_violation_timeline))
}

fn report_routes(router: OpenApiRouter<AppState>) -> OpenApiRouter<AppState> {
    router
        .routes(routes!(reports::export_employees))
        .routes(routes!(people_file_update::export_employee_file_update))
        .routes(routes!(people_file_update::check_employee_file_update))
        .routes(routes!(people_file_update::commit_employee_file_update))
        .routes(routes!(
            people_file_update::download_rejected_employee_file_update_rows
        ))
        .routes(routes!(reports::create_employee_summary_pdf))
        .routes(routes!(reports::list_reports))
        .routes(routes!(reports::get_headcount_report))
        .routes(routes!(reports::export_headcount_report))
        .routes(routes!(reports::get_attendance_report))
        .routes(routes!(reports::export_attendance_report))
        .routes(routes!(reports::get_leave_report))
        .routes(routes!(reports::export_leave_report))
        .routes(routes!(reports::get_payroll_report))
        .routes(routes!(reports::export_payroll_report))
        .routes(routes!(reports::create_payroll_handover_pdf))
        .routes(routes!(reports::create_payroll_handover_xlsx))
        .routes(routes!(reports::get_expiring_documents_report))
        .routes(routes!(reports::export_expiring_documents_report))
        .routes(routes!(reports::get_eos_liability_report))
        .routes(routes!(reports::export_eos_liability_report))
        .routes(routes!(reports::get_loans_report))
        .routes(routes!(reports::export_loans_report))
        .routes(routes!(reports::get_discipline_report))
        .routes(routes!(reports::export_discipline_report))
}

fn task_routes(router: OpenApiRouter<AppState>) -> OpenApiRouter<AppState> {
    router
        .routes(routes!(tasks::list_tasks, tasks::create_task))
        .routes(routes!(tasks::get_task_summary))
        .routes(routes!(tasks::list_task_assignees))
        .routes(routes!(tasks::get_task_report))
        .routes(routes!(tasks::bulk_update_tasks))
        .routes(routes!(tasks::get_task, tasks::update_task))
        .routes(routes!(tasks::take_task))
        .routes(routes!(tasks::start_task))
        .routes(routes!(tasks::wait_task))
        .routes(routes!(tasks::complete_task))
        .routes(routes!(tasks::reopen_task))
        .routes(routes!(tasks::cancel_task))
        .routes(routes!(tasks::close_task_unproven))
        .routes(routes!(tasks::remind_task))
        .routes(routes!(tasks::reassign_task))
        .routes(routes!(tasks::replace_task_checklist))
        .routes(routes!(tasks::tick_task_checklist_item))
        .routes(routes!(tasks::list_task_comments, tasks::add_task_comment))
        .routes(routes!(
            tasks::edit_task_comment,
            tasks::delete_task_comment
        ))
        .routes(routes!(tasks::list_task_events))
        .routes(routes!(tasks::stop_task_series))
        .routes(routes!(
            tasks::list_task_templates,
            tasks::create_task_template
        ))
        .routes(routes!(tasks::update_task_template))
        .routes(routes!(tasks::archive_task_template))
        .routes(routes!(tasks::list_task_rules, tasks::create_task_rule))
        .routes(routes!(tasks::update_task_rule))
        .routes(routes!(tasks::list_task_rule_runs))
        .routes(routes!(tasks::get_task_progress))
        .routes(routes!(
            exit_plans::list_exit_plans,
            exit_plans::create_exit_plan
        ))
        .routes(routes!(
            exit_plans::get_exit_plan,
            exit_plans::update_exit_plan
        ))
        .routes(routes!(exit_plans::set_exit_plan_status))
        .routes(routes!(exit_plans::set_exit_plan_default))
        .routes(routes!(exit_plans::duplicate_exit_plan))
        .routes(routes!(exit_plans::get_exit_plan_match))
        .routes(routes!(
            company_tasks::list_company_tasks,
            company_tasks::create_company_task
        ))
        .routes(routes!(
            company_tasks::update_company_task,
            company_tasks::remove_company_task
        ))
        .routes(routes!(company_tasks::set_company_task_active))
        .routes(routes!(company_tasks::list_chain_tasks))
        .routes(routes!(company_tasks::set_chain_tasks))
        .routes(routes!(company_tasks::get_tasks_after_approval))
}

/// The routes of [`documented`], ready to serve (without the shared middleware), with the
/// role-based permission check ([`RoleAccess`]).
pub fn router(database: Database) -> Router {
    finish(documented(), database)
}

/// [`router`] with another permission check.
pub fn router_with_access(database: Database, access: Arc<dyn AccessControl>) -> Router {
    finish_with_access(documented(), database, access)
}

/// [`router`] with sign-in (Keycloak) configured.
pub fn router_with_identity(
    database: Database,
    identity: Arc<Identity>,
    throttle: SignInThrottle,
) -> Router {
    finish_with(
        documented(),
        database,
        Arc::new(RoleAccess),
        Some(identity),
        throttle,
    )
}

/// Turns documented routes into the served router (role-based permission check); see
/// [`finish_with_access`]. Public so tests can prove the guard.
pub fn finish(routes: OpenApiRouter<AppState>, database: Database) -> Router {
    finish_with_access(routes, database, Arc::new(RoleAccess))
}

/// Turns documented routes into the served router: the undocumented-route guard, the standard
/// 404/405 fallbacks, and the state.
// The ONE place that sets fallbacks: they answer only the standard 404/405 error bodies, which
// every operation already documents as its `default` response. clippy forbids fallbacks
// everywhere else, because `route_layer` (the guard) does not wrap them (T-0031 review M1).
pub fn finish_with_access(
    routes: OpenApiRouter<AppState>,
    database: Database,
    access: Arc<dyn AccessControl>,
) -> Router {
    finish_with(routes, database, access, None, SignInThrottle::new(0))
}

/// [`finish_with_access`] with sign-in configured: the session layer
/// ([`crate::middleware::session`]) resolves the session cookie on every route.
pub fn finish_with(
    routes: OpenApiRouter<AppState>,
    database: Database,
    access: Arc<dyn AccessControl>,
    identity: Option<Arc<Identity>>,
    sign_in_throttle: SignInThrottle,
) -> Router {
    finish_full(routes, database, access, identity, sign_in_throttle, None)
}

/// [`finish_with`] with the tenant keyring (field encryption) configured or not.
pub fn finish_full(
    routes: OpenApiRouter<AppState>,
    database: Database,
    access: Arc<dyn AccessControl>,
    identity: Option<Arc<Identity>>,
    sign_in_throttle: SignInThrottle,
    keyring: Option<Arc<Keyring>>,
) -> Router {
    let files = ::files::Files::new(database.clone(), ::files::Owners::none(), None);
    finish_with_files(
        routes,
        database,
        access,
        identity,
        sign_in_throttle,
        keyring,
        files,
    )
}

/// [`finish_full`] with the file service. Every `finish*` ends here: the one place that sets the
/// standard 404 / 405 answers.
#[allow(clippy::disallowed_methods)]
pub fn finish_with_files(
    routes: OpenApiRouter<AppState>,
    database: Database,
    access: Arc<dyn AccessControl>,
    identity: Option<Arc<Identity>>,
    sign_in_throttle: SignInThrottle,
    keyring: Option<Arc<Keyring>>,
    files: ::files::Files,
) -> Router {
    let (router, document) = routes.split_for_parts();
    let operations = Arc::new(DocumentedOperations::of(&document));
    let state = AppState {
        openapi: Arc::new(document),
        database,
        access,
        registry: PERMISSION_REGISTRY,
        identity,
        sign_in_throttle,
        keyring,
        files,
    };
    router
        // Innermost (T-0156): every handler runs with its own, empty grant cache that ends with
        // the request (access::request_cache: never shared between requests, users or tenants).
        .route_layer(axum::middleware::from_fn(request_grant_cache))
        // After the session layer (T-0242 S3): a phone session's device check, keyed on the session's client kind.
        .route_layer(axum::middleware::from_fn_with_state(
            state.clone(),
            crate::middleware::device_gate,
        ))
        // Inner: runs after the documented-route guard, with the matched route known.
        .route_layer(axum::middleware::from_fn_with_state(
            state.clone(),
            crate::middleware::session,
        ))
        .route_layer(axum::middleware::from_fn_with_state(
            operations,
            require_documented,
        ))
        .fallback(error::not_found)
        .method_not_allowed_fallback(error::method_not_allowed)
        .with_state(state)
}

/// Runs the request with a fresh per-request grant cache ([`access::request_cache`]).
async fn request_grant_cache(
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    access::request_cache::scope(next.run(request)).await
}

/// The (method, path template) pairs listed in the OpenAPI document.
#[derive(Debug, Default)]
pub struct DocumentedOperations(HashSet<(Method, String)>);

impl DocumentedOperations {
    pub fn of(document: &utoipa::openapi::OpenApi) -> Self {
        let mut operations = HashSet::new();
        for (path, item) in &document.paths.paths {
            // Read the item through its JSON form: the keys are exactly the HTTP methods.
            let Ok(serde_json::Value::Object(fields)) = serde_json::to_value(item) else {
                continue;
            };
            for key in fields.keys() {
                if let Ok(method) = Method::from_bytes(key.to_ascii_uppercase().as_bytes())
                    && is_http_method(&method)
                {
                    operations.insert((method, path.clone()));
                }
            }
        }
        DocumentedOperations(operations)
    }

    pub fn contains(&self, method: &Method, path: &str) -> bool {
        // axum answers HEAD on every GET route; the document lists only GET.
        let method = if method == Method::HEAD {
            &Method::GET
        } else {
            method
        };
        self.0.contains(&(method.clone(), path.to_owned()))
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = &(Method, String)> {
        self.0.iter()
    }
}

fn is_http_method(method: &Method) -> bool {
    [
        Method::GET,
        Method::PUT,
        Method::POST,
        Method::DELETE,
        Method::OPTIONS,
        Method::HEAD,
        Method::PATCH,
        Method::TRACE,
    ]
    .contains(method)
}

async fn require_documented(
    State(operations): State<Arc<DocumentedOperations>>,
    request: Request,
    next: Next,
) -> Response {
    let route = request
        .extensions()
        .get::<MatchedPath>()
        .map(|path| path.as_str().to_owned());
    match route {
        Some(route) if operations.contains(request.method(), &route) => next.run(request).await,
        route => {
            // The route template comes from our code, never from the client.
            tracing::error!(
                route = route.as_deref().unwrap_or("UNMATCHED"),
                "route is not in the OpenAPI document"
            );
            ApiError(AppError::internal()).into_response()
        }
    }
}
