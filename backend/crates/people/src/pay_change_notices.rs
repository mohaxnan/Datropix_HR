//! Telling colleagues that the pay of an employee changed (T-0280 S7): whoever recorded a salary change, or a colleague of his, picks
//! the people after the paper of the decision is added.
//!
//! - **The notice says no amount, no reason and no name of a file.** It points to the employee and has the day of the change. It is
//!   shown in the app only, never mailed ([`alerts::email`]).
//! - **The paper opens with the reader's own rights of today** ([`crate::papers`]): a notice gives nobody a right. The answer says
//!   who of them may open it ([`PayChangeTold::opens_paper`]).
//! - **Once:** somebody who was told of this change already is not told again.

use std::collections::{BTreeSet, HashMap};

use alerts::recipients::Holders;
use alerts::{EntityType, Notice, NotificationKind, NotificationParams};
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::NaiveDate;
use kernel::{AppError, CivilDate, EmployeeRef};
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::common::{field_error, query_failed};
use crate::employment_changes::refuse_own_record;
use crate::{Ctx, EMPLOYEE_READ, EMPLOYEE_WRITE};

pub const PAY_CHANGE_NOTIFY: Action = Action::new("people.pay_change.notify");
/// The most people of one call.
pub const MAX_PEOPLE: usize = 50;
/// `params.state` of the notice to the employee himself.
const OWN: &str = "OWN";

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PayChangeNotifyInput {
    /// Who is told, 1–50 employees; the employee himself may be one of them.
    pub employee_ids: Vec<Uuid>,
}

/// What came of telling one person.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PayChangeToldState {
    /// He has the notice now.
    Told,
    /// He was told of this change before: nothing new.
    ToldBefore,
    /// He has no user that can sign in here, so nobody told him.
    NoUser,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayChangeTold {
    pub employee: EmployeeRef,
    pub state: PayChangeToldState,
    /// He may open the history of the employee and the paper of this change today (`people.employee.read`). The notice itself gives
    /// nobody that right.
    pub opens_paper: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayChangeToldList {
    /// By employee code.
    pub items: Vec<PayChangeTold>,
}

/// Needs `people.employee.read` and `people.employee.write`, as adding the paper does. 404 when `event_id` is no SALARY_CHANGE line of
/// the employee; 400 `employee_ids` LENGTH (1–50) or NOT_FOUND; 409 `employee_id` OWN_RECORD: nobody tells of his own pay. Audited with
/// the ids of those who were told.
pub async fn notify(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    (employee_id, event_id): (Uuid, Uuid),
    input: &PayChangeNotifyInput,
) -> Result<PayChangeToldList, AppError> {
    let mut tx = ctx.begin(EMPLOYEE_READ).await?;
    ctx.caller.require(&mut tx, EMPLOYEE_WRITE).await?;
    let chosen: BTreeSet<Uuid> = input.employee_ids.iter().copied().collect();
    if chosen.is_empty() || input.employee_ids.len() > MAX_PEOPLE {
        return Err(refused("LENGTH"));
    }
    let day: NaiveDate = sqlx::query_scalar(
        "SELECT effective_date FROM employment_events \
         WHERE tenant_id = $1 AND id = $2 AND employee_id = $3 AND event_type = 'SALARY_CHANGE'",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(event_id)
    .bind(employee_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(query_failed("find the salary change to tell of"))?
    .ok_or_else(AppError::not_found)?;
    refuse_own_record(&mut tx, ctx.caller, employee_id).await?;
    let chosen: Vec<Uuid> = chosen.into_iter().collect();
    let people = crate::insights::employee_refs(&mut tx, &chosen).await?;
    if people.len() != chosen.len() {
        return Err(refused("NOT_FOUND"));
    }

    let users = users_of(&mut tx, &chosen).await?;
    let readers = Holders::of(&mut tx, EMPLOYEE_READ).await?.company_wide();
    let mut items = Vec::with_capacity(people.len());
    for person in people {
        let user = users.get(&person.id).copied();
        let state = match user {
            None => PayChangeToldState::NoUser,
            Some(user) => {
                let own = person.id == employee_id;
                let notice = notice(employee_id, event_id, day, own);
                if alerts::notify(&mut tx, &notice, &[user]).await? == 0 {
                    PayChangeToldState::ToldBefore
                } else {
                    PayChangeToldState::Told
                }
            }
        };
        items.push(PayChangeTold {
            opens_paper: user.is_some_and(|user| readers.contains(&user)),
            employee: person,
            state,
        });
    }
    let told: Vec<Uuid> = items
        .iter()
        .filter(|one| one.state == PayChangeToldState::Told)
        .map(|one| one.employee.id)
        .collect();
    if !told.is_empty() {
        audit::record(
            &mut tx,
            &Actor::from_principal(&ctx.caller.principal),
            meta,
            AuditEvent {
                action: PAY_CHANGE_NOTIFY,
                entity_type: "employment_event",
                entity_id: Some(event_id),
                before: None,
                after: Some(json!({ "employee_id": employee_id, "told_employee_ids": told })),
            },
        )
        .await?;
    }
    tx.commit().await?;
    Ok(PayChangeToldList { items })
}

/// Employee → his user, when it is active.
async fn users_of(
    tx: &mut db::TenantTx,
    employees: &[Uuid],
) -> Result<HashMap<Uuid, Uuid>, AppError> {
    let mut users = crate::directory::memberships_of(tx, employees).await?;
    let ids: Vec<Uuid> = users.values().copied().collect();
    let active = approvals::org::active_members(tx, &ids).await?;
    users.retain(|_, user| active.contains(user));
    Ok(users)
}

fn notice(employee_id: Uuid, event_id: Uuid, day: NaiveDate, own: bool) -> Notice {
    Notice::new(
        NotificationKind::SalaryChanged,
        EntityType::Employee,
        employee_id,
    )
    .about(Some(employee_id))
    .with(NotificationParams {
        due_date: Some(CivilDate::from_naive(day)),
        state: own.then(|| OWN.to_owned()),
        ..NotificationParams::default()
    })
    .once_per(event_id.simple().to_string())
    .by_email(false)
}

fn refused(code: &str) -> AppError {
    AppError::validation(vec![field_error("employee_ids", code)])
}
