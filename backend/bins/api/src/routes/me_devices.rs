//! Device binding of the phone channel (card T-0242 slice 3): the employee's own phones and binding requests
//! (`/v1/me/devices`, `/v1/me/devices/binding-requests`), and HR's list and release
//! (`/v1/time/employees/{employee_id}/devices`). Thin HTTP layer over `attendance::devices`.
//!
//! - The phone's key comes only from the `X-Device-Key` header (base64url, 32 bytes); no body field carries it, and no
//!   answer, log line or audit row repeats it or its hash.
//! - The gate of every phone request is [`crate::middleware::device_gate`]; the three `/v1/me/devices` routes are on
//!   its allow-list, so an unbound phone can always ask to be bound.

use std::sync::Arc;

use access::Caller;
use attendance::Attendance;
use attendance::devices::binding::{self, BindingRequestInput};
use attendance::devices::manage::{
    self, DeviceReleaseInput, EmployeeDevice, EmployeeDevices, MyDevices,
};
use attendance::devices::{DEVICE_KEY_HEADER, Device};
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use kernel::SystemClock;
use serde::Deserialize;
use utoipa::IntoParams;
use uuid::Uuid;

use crate::auth::{Authenticated, Meta};
use crate::error::{ApiError, ErrorResponse};
use crate::extract::{ApiJson, ApiPath};
use crate::routes::AppState;

fn caller(state: &AppState, principal: access::Principal) -> Caller<'_> {
    Caller {
        principal,
        access: state.access.as_ref(),
    }
}

fn module(state: &AppState) -> Attendance {
    Attendance::new(
        state.database.clone(),
        Arc::new(SystemClock),
        Arc::new(leave::calendar::LeaveCalendar),
    )
}

/// The raw `X-Device-Key` value, if any (checked by the service; never logged).
fn device_key(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(DEVICE_KEY_HEADER)
        .and_then(|value| value.to_str().ok())
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct BindingRequestPath {
    pub request_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct EmployeePath {
    pub employee_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct EmployeeDevicePath {
    pub employee_id: Uuid,
    pub device_id: Uuid,
}

#[utoipa::path(
    get,
    path = "/v1/me/devices",
    tag = "me",
    operation_id = "getMyDevices",
    params(
        ("X-Device-Key" = Option<String>, Header, description = "This phone's key (base64url, 32 bytes): marks its row in `this_device_id`. Never stored, logged or answered.")
    ),
    responses(
        (status = 200, description = "The caller's phones, newest first (the bound one, a waiting binding request, ended rows) and the company's binding mode. Needs time.punch.self; a member with no employee: 404. Allowed for an unbound phone.", body = MyDevices),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_my_devices(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    headers: HeaderMap,
) -> Result<ApiJson<MyDevices>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        manage::mine(&module(&state), &caller, device_key(&headers)).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/me/devices/binding-requests",
    tag = "me",
    operation_id = "createMyDeviceBindingRequest",
    params(
        ("X-Device-Key" = String, Header, description = "The new phone's key: base64url without padding, exactly 32 bytes (43 characters). The only source of what is bound. Missing: 400 `x_device_key` REQUIRED; malformed: INVALID_VALUE.")
    ),
    request_body = BindingRequestInput,
    responses(
        (status = 201, description = "The binding request, PENDING: an approval request of type time.device_binding that the company's chain decides (never the requester himself). Approved: this phone becomes the bound one and the old one REPLACED. Needs time.punch.self; a member with no employee: 404. 409 `x_device_key` ALREADY_BOUND / DEVICE_BOUND_TO_OTHER (nobody named); 409 `status` REQUEST_OPEN. Allowed for an unbound phone. Audited (never the key).", body = Device),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_my_device_binding_request(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    headers: HeaderMap,
    ApiJson(input): ApiJson<BindingRequestInput>,
) -> Result<(StatusCode, ApiJson<Device>), ApiError> {
    let caller = caller(&state, principal);
    let created = binding::request(
        &module(&state),
        &caller,
        &meta,
        device_key(&headers),
        &input,
    )
    .await?;
    Ok((StatusCode::CREATED, ApiJson(created)))
}

#[utoipa::path(
    delete,
    path = "/v1/me/devices/binding-requests/{request_id}",
    tag = "me",
    operation_id = "withdrawMyDeviceBindingRequest",
    params(BindingRequestPath),
    responses(
        (status = 204, description = "Withdrawn: its approval request is cancelled and the row CANCELLED; nothing else changes. Only the requester's own (another's or unknown: 404); 409 `status` NOT_PENDING. Allowed for an unbound phone."),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn withdraw_my_device_binding_request(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<BindingRequestPath>,
) -> Result<StatusCode, ApiError> {
    let caller = caller(&state, principal);
    binding::withdraw(&module(&state), &caller, &meta, path.request_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get,
    path = "/v1/time/employees/{employee_id}/devices",
    tag = "time",
    operation_id = "listEmployeeDevices",
    params(EmployeePath),
    responses(
        (status = 200, description = "The employee's phones, newest first (at most 50), with the release reasons. Needs time.device.manage (403 without it) and a reach covering the employee; out of reach, another company's or unknown: 404.", body = EmployeeDevices),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_employee_devices(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<EmployeePath>,
) -> Result<ApiJson<EmployeeDevices>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        manage::of_employee(&module(&state), &caller, path.employee_id).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/time/employees/{employee_id}/devices/{device_id}/release",
    tag = "time",
    operation_id = "releaseEmployeeDevice",
    params(EmployeeDevicePath),
    request_body = DeviceReleaseInput,
    responses(
        (status = 200, description = "The bound phone, RELEASED; the employee's next phone request binds again by itself. Needs time.device.manage and a reach covering the employee (else 403 / 404); another employee's phone: 404; 409 `status` NOT_ACTIVE; 400 `reason` INVALID_LENGTH. Audited (never the reason).", body = EmployeeDevice),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn release_employee_device(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<EmployeeDevicePath>,
    ApiJson(input): ApiJson<DeviceReleaseInput>,
) -> Result<ApiJson<EmployeeDevice>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        manage::release(
            &module(&state),
            &caller,
            &meta,
            (path.employee_id, path.device_id),
            &input,
        )
        .await?,
    ))
}
