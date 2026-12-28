//! Who may submit a request type (card T-0147, spec 10 §3.3, decision D5): one level of AND rules
//! (legal entity, org unit with sub-units, months of service, role, employee group) plus include /
//! exclude lists. Ids and codes only. Enforced on the server for submit, on-behalf submit, the
//! picker and dry-run. Group membership is read through the org port
//! ([`crate::org::OrgDirectory::group_members`], card T-0172).

use std::collections::HashMap;

use chrono::{Datelike, NaiveDate};
use db::TenantTx;
use kernel::AppError;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::org::{AudienceCandidate, GroupMembers};
use crate::{field_error, query_failed};

const MAX_IDS: usize = 50;
const MAX_GROUPS: usize = 20;
const MAX_ROLES: usize = 20;
const MAX_PEOPLE: usize = 200;
const MAX_MONTHS: u16 = 600;

/// Who may submit (D5): every non-empty rule must hold (AND), then `include` adds and `exclude`
/// removes people. All empty = every active employee. Ids and codes only.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct Audience {
    /// The employee's legal entity is one of these (≤ 50).
    #[serde(default)]
    pub legal_entity_ids: Vec<Uuid>,
    /// The employee's org unit is one of these or below them (≤ 50).
    #[serde(default)]
    pub org_unit_ids: Vec<Uuid>,
    /// At least this many full months since the hire date (1–600).
    #[serde(default)]
    pub min_service_months: Option<u16>,
    /// The employee's user holds one of these roles (≤ 20).
    #[serde(default)]
    pub role_codes: Vec<String>,
    /// The employee is a member of one of these employee groups today (≤ 20, T-0172). A group
    /// that no longer exists admits nobody. Not written when empty, so older audiences read back
    /// unchanged.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub group_ids: Vec<Uuid>,
    /// Employees always allowed, even when the rules exclude them (≤ 200).
    #[serde(default)]
    pub include: Vec<Uuid>,
    /// Employees never allowed (≤ 200).
    #[serde(default)]
    pub exclude: Vec<Uuid>,
}

impl Audience {
    /// No rule and no list: every active employee, exactly as before the designer.
    pub fn is_everyone(&self) -> bool {
        self.has_no_rules() && self.include.is_empty() && self.exclude.is_empty()
    }

    fn has_no_rules(&self) -> bool {
        self.legal_entity_ids.is_empty()
            && self.org_unit_ids.is_empty()
            && self.min_service_months.is_none()
            && self.role_codes.is_empty()
            && self.group_ids.is_empty()
    }

    /// Shape checks (sizes, role code format); role existence is checked by the caller.
    pub fn validate(&self) -> Result<(), AppError> {
        let mut problems = Vec::new();
        for (field, len, max) in [
            ("legal_entity_ids", self.legal_entity_ids.len(), MAX_IDS),
            ("org_unit_ids", self.org_unit_ids.len(), MAX_IDS),
            ("role_codes", self.role_codes.len(), MAX_ROLES),
            ("group_ids", self.group_ids.len(), MAX_GROUPS),
            ("include", self.include.len(), MAX_PEOPLE),
            ("exclude", self.exclude.len(), MAX_PEOPLE),
        ] {
            if len > max {
                problems.push(field_error(field, "TOO_MANY"));
            }
        }
        if self
            .min_service_months
            .is_some_and(|months| !(1..=MAX_MONTHS).contains(&months))
        {
            problems.push(field_error("min_service_months", "OUT_OF_RANGE"));
        }
        for (i, code) in self.role_codes.iter().enumerate() {
            if !crate::chain::is_role_code(code) {
                problems.push(field_error(format!("role_codes[{i}]"), "INVALID_VALUE"));
            }
        }
        if problems.is_empty() {
            Ok(())
        } else {
            Err(AppError::validation(problems))
        }
    }

    /// Does the audience admit `subject_ref` on `today`? `candidate` = the subject as an ACTIVE
    /// employee (None: not one); `roles` = the role codes of his user; `groups` = the members of
    /// (at least) the audience's groups ([`group_members`]).
    pub fn admits(
        &self,
        subject_ref: Uuid,
        candidate: Option<&AudienceCandidate>,
        roles: &[String],
        groups: &GroupMembers,
        today: NaiveDate,
    ) -> bool {
        if self.exclude.contains(&subject_ref) {
            return false;
        }
        if self.include.contains(&subject_ref) || self.has_no_rules() {
            return true;
        }
        let Some(candidate) = candidate else {
            return false;
        };
        let entity = self.legal_entity_ids.is_empty()
            || candidate
                .legal_entity_id
                .is_some_and(|entity| self.legal_entity_ids.contains(&entity));
        let unit = self.org_unit_ids.is_empty()
            || candidate
                .org_units
                .iter()
                .any(|unit| self.org_unit_ids.contains(unit));
        let service = self.min_service_months.is_none_or(|months| {
            candidate
                .hire_date
                .is_some_and(|hired| full_months(hired, today) >= i64::from(months))
        });
        let role =
            self.role_codes.is_empty() || roles.iter().any(|code| self.role_codes.contains(code));
        let group = self.group_ids.is_empty()
            || self.group_ids.iter().any(|group| {
                groups
                    .get(group)
                    .is_some_and(|members| members.contains(&subject_ref))
            });
        entity && unit && service && role && group
    }
}

/// The members of the groups `audiences` name (one read for all of them; nothing is read when none
/// names a group). `only` = just that subject.
pub(crate) async fn group_members<'a>(
    engine: &crate::Approvals,
    tx: &mut TenantTx,
    audiences: impl IntoIterator<Item = &'a Audience>,
    only: Option<Uuid>,
    today: NaiveDate,
) -> Result<GroupMembers, AppError> {
    let mut groups: Vec<Uuid> = audiences
        .into_iter()
        .flat_map(|audience| audience.group_ids.iter().copied())
        .collect();
    groups.sort_unstable();
    groups.dedup();
    if groups.is_empty() {
        return Ok(GroupMembers::new());
    }
    engine.org.group_members(tx, &groups, only, today).await
}

/// Full months from `from` to `to` (0 when `to` is earlier).
pub fn full_months(from: NaiveDate, to: NaiveDate) -> i64 {
    let months = i64::from(to.year() - from.year()) * 12 + i64::from(to.month())
        - i64::from(from.month())
        - i64::from(to.day() < from.day());
    months.max(0)
}

/// The role codes of these memberships (active assignments of active users).
pub(crate) async fn roles_of(
    tx: &mut TenantTx,
    memberships: &[Uuid],
) -> Result<HashMap<Uuid, Vec<String>>, AppError> {
    if memberships.is_empty() {
        return Ok(HashMap::new());
    }
    let rows: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT mr.membership_id, mr.role_code FROM membership_roles mr JOIN user_memberships m \
           ON m.tenant_id = mr.tenant_id AND m.id = mr.membership_id AND m.status = 'active' \
         WHERE mr.tenant_id = $1 AND mr.membership_id = ANY($2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(memberships)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read audience roles"))?;
    let mut out: HashMap<Uuid, Vec<String>> = HashMap::new();
    for (membership, code) in rows {
        out.entry(membership).or_default().push(code);
    }
    Ok(out)
}

/// Is `subject_ref` admitted by `audience` now? Reads the subject through the org port. Public
/// for modules that keep an audience of their own (the letter kinds, T-0176): one rule for "who
/// may ask".
pub async fn subject_admitted(
    engine: &crate::Approvals,
    tx: &mut TenantTx,
    audience: &Audience,
    subject_ref: Uuid,
    today: NaiveDate,
) -> Result<bool, AppError> {
    if audience.is_everyone() {
        return Ok(true);
    }
    let candidates = engine
        .org
        .audience_candidates(tx, Some(subject_ref))
        .await?;
    let candidate = candidates.iter().find(|c| c.subject_ref == subject_ref);
    let roles = match candidate.and_then(|c| c.membership_id) {
        Some(membership) => roles_of(tx, &[membership])
            .await?
            .remove(&membership)
            .unwrap_or_default(),
        None => Vec::new(),
    };
    let groups = group_members(engine, tx, [audience], Some(subject_ref), today).await?;
    Ok(audience.admits(subject_ref, candidate, &roles, &groups, today))
}

/// Every active employee the audience admits now (ids, oldest first as the port lists them).
pub(crate) async fn members(
    engine: &crate::Approvals,
    tx: &mut TenantTx,
    audience: &Audience,
    today: NaiveDate,
) -> Result<Vec<Uuid>, AppError> {
    let candidates = engine.org.audience_candidates(tx, None).await?;
    let memberships: Vec<Uuid> = candidates.iter().filter_map(|c| c.membership_id).collect();
    let roles = roles_of(tx, &memberships).await?;
    let groups = group_members(engine, tx, [audience], None, today).await?;
    Ok(candidates
        .iter()
        .filter(|c| {
            let codes = c
                .membership_id
                .and_then(|m| roles.get(&m))
                .map(Vec::as_slice)
                .unwrap_or_default();
            audience.admits(c.subject_ref, Some(c), codes, &groups, today)
        })
        .map(|c| c.subject_ref)
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    #[test]
    fn full_months_counts_completed_months_only() {
        assert_eq!(full_months(date(2026, 6, 13), date(2026, 12, 13)), 6);
        assert_eq!(full_months(date(2026, 6, 14), date(2026, 12, 13)), 5);
        assert_eq!(full_months(date(2027, 1, 1), date(2026, 12, 13)), 0);
    }

    #[test]
    fn rules_are_anded_then_include_and_exclude_apply() {
        let jeddah = Uuid::now_v7();
        let branch = Uuid::now_v7();
        let today = date(2026, 12, 13);
        let person = |hired: NaiveDate, units: Vec<Uuid>| AudienceCandidate {
            subject_ref: Uuid::now_v7(),
            membership_id: None,
            legal_entity_id: Some(Uuid::now_v7()),
            org_units: units,
            hire_date: Some(hired),
        };
        let senior = person(date(2025, 1, 1), vec![branch, jeddah]);
        let junior = person(date(2026, 10, 1), vec![jeddah]);
        let elsewhere = person(date(2020, 1, 1), vec![Uuid::now_v7()]);
        let mut audience = Audience {
            org_unit_ids: vec![jeddah],
            min_service_months: Some(6),
            ..Audience::default()
        };
        let admits = |audience: &Audience, c: &AudienceCandidate| {
            audience.admits(c.subject_ref, Some(c), &[], &GroupMembers::new(), today)
        };
        assert!(admits(&audience, &senior));
        assert!(!admits(&audience, &junior));
        assert!(!admits(&audience, &elsewhere));
        audience.include.push(elsewhere.subject_ref);
        audience.exclude.push(senior.subject_ref);
        assert!(admits(&audience, &elsewhere));
        assert!(!admits(&audience, &senior));
        // A subject that is not an active employee only passes an audience without rules.
        let none = GroupMembers::new();
        assert!(!audience.admits(Uuid::now_v7(), None, &[], &none, today));
        assert!(Audience::default().admits(Uuid::now_v7(), None, &[], &none, today));
        // Roles.
        let managers = Audience {
            role_codes: vec!["manager".into()],
            ..Audience::default()
        };
        assert!(managers.admits(
            junior.subject_ref,
            Some(&junior),
            &["manager".into()],
            &none,
            today
        ));
        assert!(!managers.admits(
            junior.subject_ref,
            Some(&junior),
            &["employee".into()],
            &none,
            today
        ));
    }

    #[test]
    fn a_group_rule_admits_its_members_only() {
        let today = date(2026, 12, 20);
        let warehouse = Uuid::now_v7();
        let candidate = |id: Uuid| AudienceCandidate {
            subject_ref: id,
            membership_id: None,
            legal_entity_id: Some(Uuid::now_v7()),
            org_units: Vec::new(),
            hire_date: Some(date(2020, 1, 1)),
        };
        let member = candidate(Uuid::now_v7());
        let outsider = candidate(Uuid::now_v7());
        let groups = GroupMembers::from([(warehouse, [member.subject_ref].into())]);
        let mut audience = Audience {
            group_ids: vec![warehouse],
            ..Audience::default()
        };
        assert!(!audience.is_everyone());
        let admits = |audience: &Audience, c: &AudienceCandidate, groups: &GroupMembers| {
            audience.admits(c.subject_ref, Some(c), &[], groups, today)
        };
        assert!(admits(&audience, &member, &groups));
        assert!(!admits(&audience, &outsider, &groups));
        // A group that no longer exists (absent from the map) admits nobody, never everybody.
        assert!(!admits(&audience, &member, &GroupMembers::new()));
        // Exclude still wins; include still adds.
        audience.exclude.push(member.subject_ref);
        audience.include.push(outsider.subject_ref);
        assert!(!admits(&audience, &member, &groups));
        assert!(admits(&audience, &outsider, &groups));
        // An audience without groups is written exactly as before (no `group_ids` key).
        let plain = serde_json::to_value(Audience {
            min_service_months: Some(3),
            ..Audience::default()
        })
        .unwrap();
        assert!(plain.get("group_ids").is_none());
    }

    #[test]
    fn audience_limits() {
        let audience = Audience {
            role_codes: vec!["Bad Code".into()],
            min_service_months: Some(0),
            include: vec![Uuid::nil(); 201],
            ..Audience::default()
        };
        let fields: Vec<String> = audience
            .validate()
            .unwrap_err()
            .details
            .into_iter()
            .map(|d| d.field)
            .collect();
        assert_eq!(fields, ["include", "min_service_months", "role_codes[0]"]);
    }
}
