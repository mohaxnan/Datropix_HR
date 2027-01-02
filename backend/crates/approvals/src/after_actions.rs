//! What a path does once a request on it is approved (T-0236): tell people, each time in the app only (NOTICE) or also by
//! e-mail (EMAIL), with a text of the company if it wrote one.
//!
//! - The request takes a copy of the actions in the transaction that approves it (`engine::finish`). A later change of the
//!   path changes neither who is told nor the text of a notice that somebody has.
//! - The job [`AFTER_ACTIONS`] runs on `request.approved`, after the approval is stored: a failure here is tried again and
//!   never undoes the approval. A second run writes nothing twice (one notice per person, request and action).
//! - Nobody is told the same thing twice: a person in several actions with one text gets it once, and an action without a
//!   text adds nothing for somebody the request already told ([`crate::notices`]); EMAIL then mails the notice he has.
//! - The notice holds the number of the action, never the text: [`PathTexts`] reads it from the request when the notice is
//!   shown. The mail has the fixed words of the kind and a link, never the text (rule E1 of the mails).
//! - It names neither the employee nor an amount: who is told may not be in reach of either.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use alerts::{EntityType, Notice, NotificationKind, NotificationParams};
use db::TenantTx;
use jobs::{BoxFuture, JobContext, JobFailure, JobHandler, JobKind};
use kernel::{AppError, FieldError};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::engine::{self, RequestRow};
use crate::requests::RequestStatus;
use crate::{Approvals, field_error, query_failed};

/// Runs the actions of an approved request.
pub const AFTER_ACTIONS: JobKind = JobKind::from_static("approvals.after_actions");

pub const MAX_ACTIONS: usize = 10;
const MAX_TEXT: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AfterActionKind {
    /// A notification in the app.
    Notice,
    /// The same notification and an e-mail about it.
    Email,
}

/// Who an action tells; at least one of them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct AfterActionTo {
    /// Who sent the request.
    #[serde(default)]
    pub requester: bool,
    /// The person the request is about, when he is a user.
    #[serde(default)]
    pub subject: bool,
    /// The direct manager of that person.
    #[serde(default)]
    pub manager: bool,
    /// Up to 10 role codes: their members company-wide.
    #[serde(default)]
    pub role_codes: Vec<String>,
    /// Up to 20 people of the company.
    #[serde(default)]
    pub membership_ids: Vec<Uuid>,
}

/// One thing a path does after the approval.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct AfterAction {
    pub kind: AfterActionKind,
    pub to: AfterActionTo,
    /// 1–500 characters, shown under the notification; null = the fixed words only. Never part of the e-mail.
    #[serde(default)]
    pub text_ar: Option<String>,
    #[serde(default)]
    pub text_en: Option<String>,
}

impl AfterAction {
    fn text(&self) -> Option<(Option<&str>, Option<&str>)> {
        let text = (self.text_ar.as_deref(), self.text_en.as_deref());
        (text != (None, None)).then_some(text)
    }
}

/// The actions as they are stored: texts trimmed, an empty one is none.
pub(crate) fn tidy(actions: &[AfterAction]) -> Vec<AfterAction> {
    let text = |value: &Option<String>| {
        value
            .as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
    };
    actions
        .iter()
        .map(|action| AfterAction {
            text_ar: text(&action.text_ar),
            text_en: text(&action.text_en),
            ..action.clone()
        })
        .collect()
}

/// What is wrong with the shape of `actions`; whether the people and roles exist is checked by the caller.
pub(crate) fn problems_of(actions: &[AfterAction]) -> Vec<FieldError> {
    if actions.len() > MAX_ACTIONS {
        return vec![field_error("after_actions", "TOO_MANY")];
    }
    let mut problems = Vec::new();
    for (i, action) in actions.iter().enumerate() {
        let to = &action.to;
        if *to == AfterActionTo::default() {
            problems.push(field_error(format!("after_actions[{i}].to"), "REQUIRED"));
        }
        if to.role_codes.len() > 10 {
            let field = format!("after_actions[{i}].to.role_codes");
            problems.push(field_error(field, "TOO_MANY"));
        }
        if to.membership_ids.len() > 20 {
            let field = format!("after_actions[{i}].to.membership_ids");
            problems.push(field_error(field, "TOO_MANY"));
        }
        for (name, text) in [("text_ar", &action.text_ar), ("text_en", &action.text_en)] {
            let refused = text.as_deref().is_some_and(|text| {
                text.trim().chars().count() > MAX_TEXT
                    || text.chars().any(|c| c.is_control() && c != '\n')
            });
            if refused {
                let field = format!("after_actions[{i}].{name}");
                problems.push(field_error(field, "INVALID_VALUE"));
            }
        }
    }
    problems
}

/// One notice to write: the number of the action its text stands in (none = no text), and whether it is mailed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Message {
    text_of: Option<usize>,
    mail: bool,
}

/// Who gets what, each person each text once; `told` = the people each action names, in the same order.
fn messages(actions: &[AfterAction], told: &[Vec<Uuid>]) -> BTreeMap<Message, Vec<Uuid>> {
    let mut mailed: BTreeMap<(Option<usize>, Uuid), bool> = BTreeMap::new();
    for (action, people) in actions.iter().zip(told) {
        let text_of = action
            .text()
            .and_then(|text| actions.iter().position(|one| one.text() == Some(text)));
        for person in people {
            *mailed.entry((text_of, *person)).or_default() |= action.kind == AfterActionKind::Email;
        }
    }
    let mut messages: BTreeMap<Message, Vec<Uuid>> = BTreeMap::new();
    for ((text_of, person), mail) in mailed {
        messages
            .entry(Message { text_of, mail })
            .or_default()
            .push(person);
    }
    messages
}

/// The actions `request_id` was approved with.
async fn actions_of(
    tx: &mut TenantTx,
    request_ids: &[Uuid],
) -> Result<HashMap<Uuid, Vec<AfterAction>>, AppError> {
    let rows: Vec<(Uuid, Value)> = sqlx::query_as(
        "SELECT id, after_actions FROM approval_requests \
         WHERE tenant_id = $1 AND id = ANY($2) AND after_actions IS NOT NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(request_ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the actions of requests"))?;
    rows.into_iter()
        .map(|(id, actions)| match serde_json::from_value(actions) {
            Ok(actions) => Ok((id, actions)),
            Err(_) => {
                tracing::error!("stored actions after approval cannot be read");
                Err(AppError::internal())
            }
        })
        .collect()
}

/// The people an action names now, without the subject of a kind he must not know of (`subject_told`). Whoever is no active
/// user any more is left out when the notice is written.
async fn people_of(
    engine: &Approvals,
    tx: &mut TenantTx,
    request: &RequestRow,
    to: &AfterActionTo,
) -> Result<Vec<Uuid>, AppError> {
    let mut people: BTreeSet<Uuid> = to.membership_ids.iter().copied().collect();
    if to.requester {
        people.insert(request.requester);
    }
    if to.subject {
        people.extend(request.subject_membership);
    }
    if to.manager {
        let subject = engine.org.subject(tx, request.subject_ref).await?;
        people.extend(subject.and_then(|subject| subject.managers.first().copied()));
    }
    if !to.role_codes.is_empty() {
        let members = crate::notices::role_members(tx, &to.role_codes).await?;
        people.extend(members.into_values().flatten());
    }
    if let Some(subject) = request.subject_membership
        && subject != request.requester
        && !crate::notices::may_know(request)
    {
        people.remove(&subject);
    }
    Ok(people.into_iter().collect())
}

/// Tells everybody the actions of `request_id` name. Returns the number of new notices.
pub async fn run(engine: &Approvals, tx: &mut TenantTx, request_id: Uuid) -> Result<u64, AppError> {
    let Some(actions) = actions_of(tx, &[request_id]).await?.remove(&request_id) else {
        return Ok(0);
    };
    let Some(request) = engine::load(tx, request_id, false).await? else {
        return Ok(0);
    };
    if request.status != RequestStatus::Approved {
        return Ok(0);
    }
    let mut told = Vec::with_capacity(actions.len());
    for action in &actions {
        told.push(people_of(engine, tx, &request, &action.to).await?);
    }
    let base = Notice::new(
        NotificationKind::RequestApproved,
        EntityType::ApprovalRequest,
        request.id,
    );
    let mut written = 0;
    for (message, mut people) in messages(&actions, &told) {
        let (notice, message_no) = match message.text_of {
            Some(at) => (
                base.clone().once_per(format!("action-{at}")),
                Some(i32::try_from(at).map_err(|_| AppError::internal())?),
            ),
            None => {
                let before = [
                    base.clone().once_per(crate::notices::of_round(&request)),
                    base.clone()
                        .once_per(crate::notices::of_type_targets(&request)),
                ];
                let has = alerts::notify::told_already(tx, &before, &people, message.mail).await?;
                people.retain(|person| !has.contains(person));
                (base.clone().once_per("action"), None)
            }
        };
        let notice = notice
            .with(NotificationParams {
                request_type_code: Some(request.type_code.clone()),
                message_no,
                ..NotificationParams::default()
            })
            .by_email(message.mail)
            .mail_asked(message.mail);
        written += alerts::notify(tx, &notice, &people).await?;
    }
    Ok(written)
}

/// The outbox event as a subscribed job receives it (`jobs::subscriber_payload`).
#[derive(Debug, Deserialize)]
struct Payload {
    event: Event,
}

#[derive(Debug, Deserialize)]
struct Event {
    request_id: Uuid,
}

/// The worker's handler for [`AFTER_ACTIONS`].
pub struct AfterActionsHandler {
    engine: Approvals,
}

impl AfterActionsHandler {
    pub fn new(engine: Approvals) -> Self {
        AfterActionsHandler { engine }
    }
}

impl JobHandler for AfterActionsHandler {
    fn run<'a>(&'a self, job: &'a JobContext) -> BoxFuture<'a, Result<(), JobFailure>> {
        Box::pin(async move {
            let payload: Payload = job.payload_as()?;
            let mut tx = job.begin().await?;
            run(&self.engine, &mut tx, payload.event.request_id)
                .await
                .map_err(|_| JobFailure::retry("actions after approval failed"))?;
            tx.commit().await?;
            Ok(())
        })
    }
}

/// The texts of the notices, for the list of notifications.
#[derive(Debug, Clone, Copy, Default)]
pub struct PathTexts;

impl alerts::NoticeTexts for PathTexts {
    fn texts<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        of: &'a [(Uuid, i32)],
    ) -> alerts::NoticeTextsFuture<'a> {
        Box::pin(async move {
            let requests: BTreeSet<Uuid> = of.iter().map(|(request, _)| *request).collect();
            let requests: Vec<Uuid> = requests.into_iter().collect();
            let actions = actions_of(tx, &requests).await?;
            Ok(of
                .iter()
                .filter_map(|key| {
                    let at = usize::try_from(key.1).ok()?;
                    let action = actions.get(&key.0)?.get(at)?;
                    let text = alerts::NotificationMessage {
                        text_ar: action.text_ar.clone(),
                        text_en: action.text_en.clone(),
                    };
                    action.text().map(|_| (*key, text))
                })
                .collect())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn action(kind: AfterActionKind, text: Option<&str>) -> AfterAction {
        AfterAction {
            kind,
            to: AfterActionTo {
                requester: true,
                ..AfterActionTo::default()
            },
            text_ar: text.map(str::to_owned),
            text_en: None,
        }
    }

    #[test]
    fn a_person_gets_each_text_once() {
        use AfterActionKind::{Email, Notice};
        let (a, b) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let actions = [
            action(Notice, Some("one")),
            action(Email, Some("one")),
            action(Notice, None),
            action(Email, Some("two")),
        ];
        let told = [vec![a, b], vec![a], vec![b], vec![b]];
        let found: Vec<_> = messages(&actions, &told).into_iter().collect();
        let message = |text_of, mail| Message { text_of, mail };
        assert_eq!(
            found,
            [
                (message(None, false), vec![b]),
                (message(Some(0), false), vec![b]),
                (message(Some(0), true), vec![a]),
                (message(Some(3), true), vec![b]),
            ]
        );
    }

    #[test]
    fn the_shape_of_actions() {
        let good = action(AfterActionKind::Notice, Some("bring the papers\nto HR"));
        assert!(problems_of(std::slice::from_ref(&good)).is_empty());
        let codes = |actions: &[AfterAction]| -> Vec<(String, String)> {
            problems_of(actions)
                .into_iter()
                .map(|problem| (problem.field, problem.code))
                .collect()
        };
        let pair = |field: &str, code: &str| (field.to_owned(), code.to_owned());
        assert_eq!(
            codes(&vec![good.clone(); MAX_ACTIONS + 1]),
            [pair("after_actions", "TOO_MANY")]
        );
        let nobody = AfterAction {
            to: AfterActionTo::default(),
            text_ar: Some("x".repeat(MAX_TEXT + 1)),
            text_en: Some("a\tb".to_owned()),
            ..good.clone()
        };
        assert_eq!(
            codes(&[good, nobody]),
            [
                pair("after_actions[1].to", "REQUIRED"),
                pair("after_actions[1].text_ar", "INVALID_VALUE"),
                pair("after_actions[1].text_en", "INVALID_VALUE"),
            ]
        );
    }

    #[test]
    fn an_empty_text_is_none() {
        let stored = tidy(&[action(AfterActionKind::Notice, Some("  "))]);
        assert_eq!(stored[0].text_ar, None);
        assert_eq!(stored[0].text(), None);
    }
}
