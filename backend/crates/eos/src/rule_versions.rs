//! The versions of the end-of-service rules and their corrections (T-0290, migration 0166).
//!
//! A version starts on a day and never changes. One that is wrong is corrected for the same day: the correction holds the whole
//! rules again and is in force from then on, the version and earlier corrections stay readable. A settlement keeps the one it was
//! calculated with ([`used`]); a draft takes the newest at its next calculation ([`rules_on`]).

use std::collections::HashMap;

use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, Timestamp};
use serde::Serialize;
use sqlx::Row;
use uuid::Uuid;

use crate::rules::EosRules;
use crate::settlements::{EosRulesVersion, Settlement};
use crate::{conflict, invalid, query_failed};

const REASON_LENGTH: std::ops::RangeInclusive<usize> = 10..=500;

/// The rules in force on a day.
pub(crate) struct InForce {
    /// The version, or its newest correction.
    pub id: Uuid,
    /// Is it a correction?
    pub corrected: bool,
    pub from: NaiveDate,
    pub rules: EosRules,
    pub needs_verification: bool,
}

/// The settlements calculated with one version, by what a correction does to them. Cancelled ones are not counted.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EosRulesUse {
    /// Take the newest correction at their next calculation, the one at the sending included.
    pub drafts: i64,
    /// Wait for a decision: they keep their amounts and say RULES_CORRECTED.
    pub sent: i64,
    /// Confirmed and not paid: they keep their amounts.
    pub confirmed: i64,
    /// Paid: they keep their amounts.
    pub paid: i64,
}

fn read_rules(value: serde_json::Value) -> Result<(EosRules, bool), AppError> {
    let mut rules: EosRules = serde_json::from_value(value).map_err(|_| AppError::internal())?;
    // T-0152: a version written before a termination type existed reads with the law's policy, flagged.
    let completed = !rules.complete_awards().is_empty();
    Ok((rules, completed))
}

/// The rules in force on `on`: the latest version starting on or before it (the oldest one when every version starts later), as
/// its newest correction says.
pub(crate) async fn rules_on(tx: &mut TenantTx, on: NaiveDate) -> Result<InForce, AppError> {
    let row: Option<(Uuid, bool, NaiveDate, serde_json::Value, bool)> = sqlx::query_as(
        "SELECT COALESCE(c.id, r.id), c.id IS NOT NULL, r.effective_from, COALESCE(c.rules, r.rules), \
           COALESCE(c.needs_verification, r.needs_verification) \
         FROM eos_rules r LEFT JOIN LATERAL (SELECT o.id, o.rules, o.needs_verification FROM eos_rule_corrections o \
           WHERE o.tenant_id = r.tenant_id AND o.rules_id = r.id ORDER BY o.seq DESC LIMIT 1) c ON true \
         WHERE r.tenant_id = $1 \
         ORDER BY (r.effective_from <= $2) DESC, \
                  CASE WHEN r.effective_from <= $2 THEN r.effective_from END DESC NULLS LAST, r.effective_from LIMIT 1",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(on)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read eos rules"))?;
    let (id, corrected, from, value, verify) = row.ok_or_else(AppError::internal)?;
    let (rules, completed) = read_rules(value)?;
    Ok(InForce {
        id,
        corrected,
        from,
        rules,
        needs_verification: verify || completed,
    })
}

/// The rules `settlement` was calculated with, and whether they were corrected since. One calculated before corrections existed
/// names no version: it used the one that starts on its `rules_effective_from`. `None` when no version starts then.
pub(crate) async fn used(
    tx: &mut TenantTx,
    settlement: &Settlement,
) -> Result<Option<(EosRules, bool)>, AppError> {
    let row: Option<(serde_json::Value, bool)> = sqlx::query_as(
        "SELECT COALESCE(c.rules, r.rules), EXISTS (SELECT 1 FROM eos_rule_corrections o WHERE o.tenant_id = r.tenant_id \
           AND o.rules_id = r.id AND o.seq > COALESCE(c.seq, 0)) \
         FROM eos_rules r LEFT JOIN eos_rule_corrections c ON c.tenant_id = r.tenant_id AND c.rules_id = r.id AND c.id = $3 \
         WHERE r.tenant_id = $1 AND r.effective_from = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(settlement.rules_effective_from.as_naive())
    .bind(settlement.rules_version_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read the rules of a settlement"))?;
    row.map(|(value, corrected)| Ok((read_rules(value)?.0, corrected)))
        .transpose()
}

/// Every version by its day, each followed by its corrections in the order they were written.
pub(crate) async fn all(tx: &mut TenantTx) -> Result<Vec<EosRulesVersion>, AppError> {
    let failed = || query_failed("list eos rules");
    let rows = sqlx::query(
        "SELECT r.id, r.effective_from, r.rules, r.needs_verification, r.created_at, 0 AS seq, NULL::text AS reason, \
           NULL::uuid AS created_by FROM eos_rules r WHERE r.tenant_id = $1 \
         UNION ALL \
         SELECT c.id, r.effective_from, c.rules, c.needs_verification, c.created_at, c.seq, c.reason, c.created_by_membership_id \
         FROM eos_rule_corrections c JOIN eos_rules r ON r.tenant_id = c.tenant_id AND r.id = c.rules_id WHERE c.tenant_id = $1 \
         ORDER BY effective_from, seq",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_all(&mut **tx)
    .await
    .map_err(failed())?;
    let mut uses = uses(tx).await?;
    let mut authors: Vec<Option<Uuid>> = Vec::with_capacity(rows.len());
    let mut versions: Vec<EosRulesVersion> = Vec::with_capacity(rows.len());
    for row in &rows {
        let id: Uuid = row.try_get("id").map_err(failed())?;
        let from: NaiveDate = row.try_get("effective_from").map_err(failed())?;
        let value: serde_json::Value = row.try_get("rules").map_err(failed())?;
        let verify: bool = row.try_get("needs_verification").map_err(failed())?;
        let created: DateTime<Utc> = row.try_get("created_at").map_err(failed())?;
        let seq: i32 = row.try_get("seq").map_err(failed())?;
        let (rules, completed) = read_rules(value)?;
        // A correction follows what it replaces.
        let replaces_id = match versions.last_mut().filter(|_| seq > 0) {
            Some(before) => {
                before.replaced_by_id = Some(id);
                Some(before.id)
            }
            None => None,
        };
        authors.push(row.try_get("created_by").map_err(failed())?);
        versions.push(EosRulesVersion {
            id,
            effective_from: CivilDate::from_naive(from),
            below_law: rules.below_legal_minimum(),
            above_law: rules.above_legal_minimum(),
            rules,
            needs_verification: verify || completed,
            created_at: Timestamp::from_datetime(created),
            replaces_id,
            replaced_by_id: None,
            correction_reason: row.try_get("reason").map_err(failed())?,
            created_by: None,
            used_by: uses.remove(&id).unwrap_or_default(),
        });
    }
    let members: Vec<Uuid> = authors.iter().flatten().copied().collect();
    if !members.is_empty() {
        let people = people::insights::refs_by_employee_or_membership(tx, &members).await?;
        for (version, author) in versions.iter_mut().zip(authors) {
            version.created_by = author.and_then(|member| people.get(&member).cloned());
        }
    }
    Ok(versions)
}

/// The settlements per version or correction they were calculated with.
async fn uses(tx: &mut TenantTx) -> Result<HashMap<Uuid, EosRulesUse>, AppError> {
    let rows: Vec<(Uuid, i64, i64, i64, i64)> = sqlx::query_as(
        "SELECT v.version_id, count(*) FILTER (WHERE v.status = 'DRAFT'), \
           count(*) FILTER (WHERE v.status = 'PENDING_APPROVAL'), \
           count(*) FILTER (WHERE v.status = 'CONFIRMED' AND NOT v.paid), \
           count(*) FILTER (WHERE v.status = 'CONFIRMED' AND v.paid) \
         FROM (SELECT COALESCE((s.calculation->>'rules_version_id')::uuid, r.id) AS version_id, s.status, \
             EXISTS (SELECT 1 FROM eos_settlement_payments p WHERE p.tenant_id = s.tenant_id AND p.settlement_id = s.id \
               AND NOT EXISTS (SELECT 1 FROM eos_settlement_payment_reversals b WHERE b.tenant_id = p.tenant_id \
                 AND b.payment_id = p.id)) AS paid \
           FROM eos_settlements s LEFT JOIN eos_rules r ON r.tenant_id = s.tenant_id \
             AND r.effective_from = (s.calculation->>'rules_effective_from')::date \
           WHERE s.tenant_id = $1 AND s.status <> 'CANCELLED') v \
         WHERE v.version_id IS NOT NULL GROUP BY v.version_id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("count the settlements of eos rules"))?;
    Ok(rows
        .into_iter()
        .map(|(id, drafts, sent, confirmed, paid)| {
            let one = EosRulesUse {
                drafts,
                sent,
                confirmed,
                paid,
            };
            (id, one)
        })
        .collect())
}

/// What is corrected and why, as sent. `None` = a new version.
pub(crate) fn correction(
    replaces_id: Option<Uuid>,
    reason: Option<&str>,
) -> Result<Option<(Uuid, &str)>, AppError> {
    let reason = reason.map(str::trim).filter(|text| !text.is_empty());
    match (replaces_id, reason) {
        (None, None) => Ok(None),
        (None, Some(_)) => Err(invalid("correction_reason", "NOT_ALLOWED")),
        (Some(_), None) => Err(invalid("correction_reason", "REQUIRED")),
        (Some(_), Some(text)) if !REASON_LENGTH.contains(&text.chars().count()) => {
            Err(invalid("correction_reason", "LENGTH"))
        }
        (Some(id), Some(text)) => Ok(Some((id, text))),
    }
}

/// Stores the correction of `replaces`, the version or correction in force on `from`, and answers its id.
pub(crate) async fn correct(
    tx: &mut TenantTx,
    by: Uuid,
    (replaces, reason): (Uuid, &str),
    from: NaiveDate,
    rules: &serde_json::Value,
    needs_verification: bool,
) -> Result<Uuid, AppError> {
    let replaced = || {
        conflict(
            "That version was corrected already: read the rules again and correct the newest one.",
            "replaces_id",
            "REPLACED",
        )
    };
    let found: Option<(Uuid, NaiveDate, i32, i32)> = sqlx::query_as(
        "SELECT r.id, r.effective_from, COALESCE(c.seq, 0), (SELECT COALESCE(max(o.seq), 0) FROM eos_rule_corrections o \
           WHERE o.tenant_id = r.tenant_id AND o.rules_id = r.id) \
         FROM eos_rules r LEFT JOIN eos_rule_corrections c ON c.tenant_id = r.tenant_id AND c.rules_id = r.id AND c.id = $2 \
         WHERE r.tenant_id = $1 AND (r.id = $2 OR c.id IS NOT NULL)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(replaces)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find the eos rules to correct"))?;
    let (rules_id, day, seq, newest) = found.ok_or_else(|| invalid("replaces_id", "NOT_FOUND"))?;
    if day != from {
        return Err(invalid("effective_from", "DAY_MISMATCH"));
    }
    if seq != newest {
        return Err(replaced());
    }
    // Two at once take the same number: the second finds it taken.
    let id: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO eos_rule_corrections (tenant_id, rules_id, seq, rules, needs_verification, reason, \
           created_by_membership_id) VALUES ($1, $2, $3, $4, $5, $6, $7) \
         ON CONFLICT (tenant_id, rules_id, seq) DO NOTHING RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(rules_id)
    .bind(newest + 1)
    .bind(rules)
    .bind(needs_verification)
    .bind(reason)
    .bind(by)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("insert eos rules correction"))?;
    id.ok_or_else(replaced)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_correction_needs_a_reason_and_only_a_correction_has_one() {
        let id = Uuid::from_u128(1);
        let code =
            |r: Result<Option<(Uuid, &str)>, AppError>| r.unwrap_err().details[0].code.clone();
        assert_eq!(correction(None, Some("  ")).unwrap(), None);
        assert_eq!(code(correction(None, Some("a wrong rate"))), "NOT_ALLOWED");
        assert_eq!(code(correction(Some(id), None)), "REQUIRED");
        assert_eq!(code(correction(Some(id), Some("   "))), "REQUIRED");
        assert_eq!(code(correction(Some(id), Some(" too short "))), "LENGTH");
        assert_eq!(code(correction(Some(id), Some(&"x".repeat(501)))), "LENGTH");
        assert_eq!(
            correction(Some(id), Some(" a wrong rate ")).unwrap(),
            Some((id, "a wrong rate"))
        );
    }
}
