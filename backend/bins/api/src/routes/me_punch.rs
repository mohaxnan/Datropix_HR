//! The employee's own check-in / check-out (card T-0242 slice 2): `/v1/me/punch-status`, `/v1/me/punches`,
//! `/v1/me/privacy-notices/{notice_key}/acknowledgements`, and HR's read of a kept position
//! `/v1/time/punches/{punch_id}/position`. Thin HTTP layer over `attendance::self_punch`.
//!
//! - The channel is the session's client kind (T-0245, [`SessionClient`]): `WEB` → the browser, `MOBILE_APP` → the
//!   phone. No header, query or body decides it.
//! - `POST /v1/me/punches` needs a uuid `Idempotency-Key` header (400 without it) and counts at most
//!   [`ATTEMPTS_PER_MINUTE`] attempts per membership (429 above; keyed on the membership, never the address).
//! - Both POSTs keep the CSRF check of the session layer (no exemption).
//! - A phone punch reads the device gate's verdict ([`crate::middleware::device_gate`], slice 3): in a company that
//!   binds phones, only the employee's bound phone punches (422 DEVICE_NOT_BOUND / DEVICE_BOUND_TO_OTHER).
//! - A refused punch is a 422 with its own body ([`SelfPunchRefused`]: a code, a fixed message and, for
//!   OUTSIDE_FENCE, the nearest allowed place by name and distance). No answer but the position read carries
//!   coordinates, and nothing here logs a request body.

use std::num::NonZeroU32;
use std::sync::{Arc, LazyLock};

use access::Caller;
use attendance::Attendance;
use attendance::devices::{DeviceCheck, DeviceVerdict};
use attendance::punch_location::PunchChannel;
use attendance::punch_reminders::{self, MyPunchReminders, PunchReminderMutes};
use attendance::self_punch::{
    self, PunchNotice, PunchNoticeAckInput, PunchPosition, PunchStatus, SelfPunchCreated,
    SelfPunchInput, SelfPunchOutcome, SelfPunchRefused,
};
use axum::Extension;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use governor::{DefaultKeyedRateLimiter, Quota, RateLimiter};
use kernel::{AppError, ClientKind, ErrorCode, FieldError, SystemClock};
use serde::Deserialize;
use tenancy::settings::DeviceBindingMode;
use utoipa::IntoParams;
use uuid::Uuid;

use crate::auth::{Authenticated, Meta, SessionClient};
use crate::error::{ApiError, ErrorResponse};
use crate::extract::{ApiJson, ApiPath};
use crate::routes::AppState;

/// Self-punch attempts one membership may send per minute (security H S2-11).
pub const ATTEMPTS_PER_MINUTE: u32 = 6;
/// Above this many tracked memberships, those back at full budget are forgotten.
const MAX_TRACKED: usize = 10_000;
/// The header that makes a punch request safe to retry.
pub const IDEMPOTENCY_KEY_HEADER: &str = "idempotency-key";

static ATTEMPTS: LazyLock<DefaultKeyedRateLimiter<Uuid>> = LazyLock::new(|| {
    RateLimiter::keyed(Quota::per_minute(
        NonZeroU32::new(ATTEMPTS_PER_MINUTE).unwrap_or(NonZeroU32::MIN),
    ))
});

/// True when this membership may send one more self-punch attempt now (and counts it).
fn attempt_allowed(membership_id: Uuid) -> bool {
    let allowed = ATTEMPTS.check_key(&membership_id).is_ok();
    if ATTEMPTS.len() > MAX_TRACKED {
        ATTEMPTS.retain_recent();
    }
    allowed
}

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
    .with_payroll_locks(Arc::new(payroll::time_locks::LockedMonths))
}

/// What the device gate found; a phone request it did not see is treated as an unbound phone (fail closed).
fn device_of(kind: ClientKind, gate: Option<DeviceCheck>) -> DeviceCheck {
    match (kind, gate) {
        (ClientKind::Web, _) => DeviceCheck::WEB,
        (ClientKind::MobileApp, Some(check)) => check,
        (ClientKind::MobileApp, None) => DeviceCheck {
            mode: DeviceBindingMode::BlockPunch,
            verdict: DeviceVerdict::NotBound,
        },
    }
}

/// The punch channel of a session's client kind.
const fn channel_of(kind: ClientKind) -> PunchChannel {
    match kind {
        ClientKind::Web => PunchChannel::Web,
        ClientKind::MobileApp => PunchChannel::Mobile,
    }
}

fn invalid(field: &str, code: &str) -> AppError {
    AppError::validation(vec![FieldError {
        field: field.to_owned(),
        code: code.to_owned(),
    }])
}

/// The request's `Idempotency-Key`: 400 `idempotency_key` REQUIRED / INVALID_VALUE (the value is never echoed).
fn idempotency_key(headers: &HeaderMap) -> Result<Uuid, AppError> {
    let value = headers
        .get(IDEMPOTENCY_KEY_HEADER)
        .ok_or_else(|| invalid("idempotency_key", "REQUIRED"))?;
    value
        .to_str()
        .ok()
        .and_then(|text| Uuid::try_parse(text.trim()).ok())
        .ok_or_else(|| invalid("idempotency_key", "INVALID_VALUE"))
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct NoticePath {
    /// The notice: `time.self_punch` (any other key: 404).
    pub notice_key: String,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct PunchPath {
    pub punch_id: Uuid,
}

#[utoipa::path(
    get,
    path = "/v1/me/punch-status",
    tag = "me",
    operation_id = "getMyPunchStatus",
    responses(
        (status = 200, description = "What the caller's punch screen needs: whether the company switched self check-in on, his location policy (name, mode, channels), the channel of this session, the proposed direction, today's punches with their verdicts, the fences he may punch at (company data) and the privacy notice with the company's values. Needs time.punch.self; a member with no employee: 404.", body = PunchStatus),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_my_punch_status(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    SessionClient(kind): SessionClient,
) -> Result<ApiJson<PunchStatus>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        self_punch::status(&module(&state), &caller, channel_of(kind)).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/me/punches",
    tag = "me",
    operation_id = "createMyPunch",
    params(
        ("Idempotency-Key" = Uuid, Header, description = "A new uuid per tap, reused only for an automatic retry of the same tap. The same key with the same request answers the first punch again; with another request: 422 IDEMPOTENCY_KEY_REUSED. Missing or not a uuid: 400 `idempotency_key`.")
    ),
    request_body = SelfPunchInput,
    responses(
        (status = 201, description = "The punch, at the server's clock, on the caller's own employee. Inside a fence: the place, no coordinates kept. Outside (ANYWHERE mode) or flagged: the coordinates are kept rounded to 4 decimals when the policy keeps them, for the company's retention days. Needs time.punch.self; a member with no employee: 404; at most 6 attempts per minute (429). Audited (ids, verdict, flags).", body = SelfPunchCreated),
        (status = 422, description = "Refused; nothing was stored. `code` says why; `nearest` (OUTSIDE_FENCE only) names the nearest place the policy allows, never coordinates.", body = SelfPunchRefused),
        (status = "default", description = "Any error, in the standard error format. An unknown field (e.g. `employee_id`, `punched_at`) is a 400 that names no value.", body = ErrorResponse)
    )
)]
pub async fn create_my_punch(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    SessionClient(kind): SessionClient,
    Meta(meta): Meta,
    gate: Option<Extension<DeviceCheck>>,
    headers: HeaderMap,
    ApiJson(input): ApiJson<SelfPunchInput>,
) -> Result<Response, ApiError> {
    if !attempt_allowed(principal.membership_id) {
        return Err(AppError::new(
            ErrorCode::RateLimited,
            "Too many check-in attempts. Wait a minute and try again.",
        )
        .into());
    }
    let key = idempotency_key(&headers)?;
    let caller = caller(&state, principal);
    let outcome = self_punch::punch(
        &module(&state),
        &caller,
        &meta,
        (
            channel_of(kind),
            device_of(kind, gate.map(|Extension(check)| check)),
        ),
        key,
        &input,
    )
    .await?;
    Ok(match outcome {
        SelfPunchOutcome::Recorded(created) => {
            (StatusCode::CREATED, ApiJson(created)).into_response()
        }
        SelfPunchOutcome::Refused(refused) => {
            (StatusCode::UNPROCESSABLE_ENTITY, ApiJson(refused)).into_response()
        }
    })
}

#[utoipa::path(
    post,
    path = "/v1/me/privacy-notices/{notice_key}/acknowledgements",
    tag = "me",
    operation_id = "acknowledgeMyPrivacyNotice",
    params(NoticePath),
    request_body = PunchNoticeAckInput,
    responses(
        (status = 201, description = "\"I have read this\" for the shown version of the self-punch notice (`notice_key` = time.self_punch). A notice acknowledgement, not consent: it is never withdrawn, and nothing is written to the consent ledger. The same version again changes nothing. Needs time.punch.self; 404 for another notice key or a member with no employee; 400 `channel` NOT_SESSION_CHANNEL; 409 `version` NOTICE_VERSION_CHANGED (show the notice again).", body = PunchNotice),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn acknowledge_my_privacy_notice(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    SessionClient(kind): SessionClient,
    ApiPath(path): ApiPath<NoticePath>,
    ApiJson(input): ApiJson<PunchNoticeAckInput>,
) -> Result<(StatusCode, ApiJson<PunchNotice>), ApiError> {
    if path.notice_key != ::privacy::notice::SELF_PUNCH {
        return Err(AppError::not_found().into());
    }
    let caller = caller(&state, principal);
    let notice =
        self_punch::acknowledge_notice(&module(&state), &caller, channel_of(kind), &input).await?;
    Ok((StatusCode::CREATED, ApiJson(notice)))
}

#[utoipa::path(
    get,
    path = "/v1/time/punches/{punch_id}/position",
    tag = "time",
    operation_id = "getPunchPosition",
    params(PunchPath),
    responses(
        (status = 200, description = "The kept coordinates of one punch (outside every fence), rounded to 4 decimals. Needs time.punch_position.read (403 without it) and a reach covering the punch's employee; out of reach, another company's, none kept or already deleted: 404. Every answer is audited (who, which punch; never the coordinates).", body = PunchPosition),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_punch_position(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PunchPath>,
) -> Result<ApiJson<PunchPosition>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        self_punch::position(&module(&state), &caller, &meta, path.punch_id).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/me/punch-reminders",
    tag = "me",
    operation_id = "getMyPunchReminders",
    responses(
        (status = 200, description = "The company's four punch reminders (minutes; null = switched off) and which of the two optional ones the caller muted for himself. Needs time.punch.self; a member with no employee: 404.", body = MyPunchReminders),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_my_punch_reminders(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<MyPunchReminders>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        punch_reminders::mine(&module(&state), &caller).await?,
    ))
}

#[utoipa::path(
    put,
    path = "/v1/me/punch-reminders",
    tag = "me",
    operation_id = "updateMyPunchReminders",
    request_body = PunchReminderMutes,
    responses(
        (status = 200, description = "Stored on the caller's own employee: `before_start` true = no reminder before the shift starts, `before_end` true = none before it ends. The reminders before the late grace ends and after a missing check-out cannot be muted. Needs time.punch.self; a member with no employee: 404. Audited.", body = MyPunchReminders),
        (status = "default", description = "Any error, in the standard error format. An unknown field is a 400.", body = ErrorResponse)
    )
)]
pub async fn update_my_punch_reminders(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<PunchReminderMutes>,
) -> Result<ApiJson<MyPunchReminders>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        punch_reminders::set_mine(&module(&state), &caller, &meta, &input).await?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_idempotency_key_is_a_uuid_header() {
        let mut headers = HeaderMap::new();
        let missing = idempotency_key(&headers).unwrap_err();
        assert_eq!(missing.details[0].code, "REQUIRED");
        headers.insert(IDEMPOTENCY_KEY_HEADER, "not-a-uuid".parse().unwrap());
        let bad = idempotency_key(&headers).unwrap_err();
        assert_eq!(bad.details[0].code, "INVALID_VALUE");
        assert!(!bad.message.contains("not-a-uuid"));
        let key = Uuid::now_v7();
        headers.insert(IDEMPOTENCY_KEY_HEADER, key.to_string().parse().unwrap());
        assert_eq!(idempotency_key(&headers).unwrap(), key);
    }

    #[test]
    fn a_membership_gets_six_attempts_a_minute() {
        let membership = Uuid::now_v7();
        for _ in 0..ATTEMPTS_PER_MINUTE {
            assert!(attempt_allowed(membership));
        }
        assert!(!attempt_allowed(membership));
        // Another membership has its own budget.
        assert!(attempt_allowed(Uuid::now_v7()));
    }

    #[test]
    fn a_phone_request_the_gate_did_not_see_is_not_bound() {
        assert_eq!(device_of(ClientKind::Web, None), DeviceCheck::WEB);
        assert_eq!(
            device_of(ClientKind::MobileApp, None).verdict,
            DeviceVerdict::NotBound
        );
        let bound = DeviceCheck {
            mode: DeviceBindingMode::BlockApp,
            verdict: DeviceVerdict::Bound {
                device_id: Uuid::now_v7(),
            },
        };
        assert_eq!(device_of(ClientKind::MobileApp, Some(bound)), bound);
    }

    #[test]
    fn the_channel_follows_the_session() {
        assert_eq!(channel_of(ClientKind::Web), PunchChannel::Web);
        assert_eq!(channel_of(ClientKind::MobileApp), PunchChannel::Mobile);
    }
}
