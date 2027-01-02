//! Whom a rule of the violation table applies to (T-0299): the `approvals` audience ([`Audience`]), stored on the rule.
//! No own rule engine; who is admitted is the answer of [`approvals::audience::subject_admitted`].
//!
//! A rule is checked when a violation is recorded, previewed or reported (400 `violation_code` NOT_FOR_EMPLOYEE), never
//! again afterwards: a recorded violation and a report that waits keep standing when the rule changes. Only who manages the
//! rules sees the audience; who records hears that a rule does not apply to somebody, not why.
//!
//! A group an audience names is a use of that group ([`RuleGroupUses`]): it is locked while the rule is saved and is not
//! deleted while a rule names it.

use access::Caller;
use approvals::audience::Audience;
use db::TenantTx;
use kernel::{AppError, FieldError};
use people::groups::uses::{GroupUse, GroupUseFuture, GroupUseKind, GroupUseSource};
use uuid::Uuid;

use crate::types::ViolationType;
use crate::{Discipline, field_error, query_failed};

/// Does `rule` apply to `employee` today?
pub(crate) async fn applies(
    module: &Discipline,
    tx: &mut TenantTx,
    rule: &ViolationType,
    employee: Uuid,
) -> Result<bool, AppError> {
    match &rule.applies_to {
        Some(audience) => {
            let engine = &module.approvals;
            let today = module.today();
            approvals::audience::subject_admitted(engine, tx, audience, employee, today).await
        }
        None => Ok(true),
    }
}

/// The checks of an audience being saved, every problem at once on `applies_to.<field>`: its shape, every role and every
/// group exists (the groups locked until the commit). Then 403 unless the caller may see who the groups admit.
pub(crate) async fn check(
    module: &Discipline,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    audience: &Audience,
) -> Result<(), AppError> {
    audience.validate().map_err(|mut error| {
        for detail in &mut error.details {
            detail.field = format!("applies_to.{}", detail.field);
        }
        error
    })?;
    let mut problems: Vec<FieldError> = Vec::new();
    for (i, code) in audience.role_codes.iter().enumerate() {
        if access::roles::find_role(tx, code).await?.is_none() {
            let field = format!("applies_to.role_codes[{i}]");
            problems.push(field_error(field, "NOT_FOUND"));
        }
    }
    let found = people::groups::lock_shared(tx, &audience.group_ids).await?;
    for (i, group) in audience.group_ids.iter().enumerate() {
        if !found.contains(group) {
            let field = format!("applies_to.group_ids[{i}]");
            problems.push(field_error(field, "NOT_FOUND"));
        }
    }
    if !problems.is_empty() {
        return Err(AppError::validation(problems));
    }
    if audience.group_ids.is_empty() {
        return Ok(());
    }
    let org = module.approvals.org.clone();
    org.require_group_reader(tx, caller, &audience.group_ids)
        .await
}

/// The rules whose audience names a group: the port of `people::groups::uses`, registered by the composition root. A rule
/// that is switched off keeps its group, because it can be switched on again.
#[derive(Debug, Clone, Copy, Default)]
pub struct RuleGroupUses;

impl GroupUseSource for RuleGroupUses {
    fn kind(&self) -> GroupUseKind {
        GroupUseKind::ViolationRuleAudience
    }

    fn uses_of<'a>(&'a self, tx: &'a mut TenantTx, group_id: Uuid) -> GroupUseFuture<'a> {
        Box::pin(async move {
            let rows: Vec<(Uuid, String, String, String)> = sqlx::query_as(
                "SELECT id, code, name_ar, name_en FROM discipline_violation_types \
                 WHERE tenant_id = $1 AND applies_to -> 'group_ids' @> jsonb_build_array($2::text) ORDER BY code",
            )
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(group_id.to_string())
            .fetch_all(&mut **tx)
            .await
            .map_err(query_failed("list violation rules using a group"))?;
            Ok(rows
                .into_iter()
                .map(|(id, code, name_ar, name_en)| GroupUse {
                    kind: GroupUseKind::ViolationRuleAudience,
                    id,
                    code: Some(code),
                    name_ar,
                    name_en,
                })
                .collect())
        })
    }
}
