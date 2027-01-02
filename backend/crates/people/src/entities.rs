//! Which legal entity somebody belonged to on a given day (T-0149). `employees` holds today's one
//! only; the moves are TRANSFER events of the employment history, written by
//! [`crate::employees::update`] in the transaction of the change and effective on the day it was
//! entered. So what was true of a past day never changes.

use std::collections::{BTreeSet, HashMap};

use chrono::NaiveDate;
use db::TenantTx;
use kernel::AppError;
use uuid::Uuid;

use crate::common::query_failed;
use crate::directory::EmployeeFacts;

/// The legal entities of one person over time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntityHistory {
    today: Uuid,
    /// The day of each move and the legal entity he left, oldest first.
    moves: Vec<(NaiveDate, Uuid)>,
}

impl EntityHistory {
    /// `moves` = the day of each move and the legal entity he left, oldest first.
    pub fn new(today: Uuid, moves: Vec<(NaiveDate, Uuid)>) -> Self {
        EntityHistory { today, moves }
    }

    /// The legal entity of `day`; a day of a move belongs to the one he moved to.
    pub fn on(&self, day: NaiveDate) -> Uuid {
        self.moves
            .iter()
            .find(|(moved, _)| *moved > day)
            .map_or(self.today, |(_, left)| *left)
    }

    /// His first and last day in `entity` inside `from..=to` (a month or so: every day is looked at).
    pub fn days_in(
        &self,
        entity: Uuid,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Option<(NaiveDate, NaiveDate)> {
        let mut days = from
            .iter_days()
            .take_while(|day| *day <= to)
            .filter(|day| self.on(*day) == entity);
        let first = days.next()?;
        Some((first, days.last().unwrap_or(first)))
    }

    /// Every legal entity of a day of `from..=to`.
    pub fn between(&self, from: NaiveDate, to: NaiveDate) -> BTreeSet<Uuid> {
        if to < from {
            return BTreeSet::new();
        }
        let moves = self.moves.iter().map(|(moved, _)| *moved);
        std::iter::once(from)
            .chain(moves.filter(|moved| from < *moved && *moved <= to))
            .map(|day| self.on(day))
            .collect()
    }
}

/// The history of each of `people`, by employee id.
pub async fn entity_histories(
    tx: &mut TenantTx,
    people: &[EmployeeFacts],
) -> Result<HashMap<Uuid, EntityHistory>, AppError> {
    let now: Vec<(Uuid, Uuid)> = people
        .iter()
        .map(|person| (person.id, person.legal_entity_id))
        .collect();
    histories_of(tx, &now).await
}

/// [`entity_histories`] of (employee, his legal entity of today).
pub(crate) async fn histories_of(
    tx: &mut TenantTx,
    people: &[(Uuid, Uuid)],
) -> Result<HashMap<Uuid, EntityHistory>, AppError> {
    let ids: Vec<Uuid> = people.iter().map(|(person, _)| *person).collect();
    let rows: Vec<(Uuid, NaiveDate, Uuid)> = sqlx::query_as(
        "SELECT e.employee_id, e.effective_date, (change->>'before')::uuid FROM employment_events e \
         CROSS JOIN LATERAL jsonb_array_elements(e.changes) AS change \
         WHERE e.tenant_id = $1 AND e.employee_id = ANY($2) AND e.event_type = 'TRANSFER' \
           AND change->>'field' = 'legal_entity_id' AND change->>'before' IS NOT NULL \
         ORDER BY e.employee_id, e.effective_date, e.created_at, e.id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read moves between legal entities"))?;
    let mut moves: HashMap<Uuid, Vec<(NaiveDate, Uuid)>> = HashMap::new();
    for (employee, day, left) in rows {
        moves.entry(employee).or_default().push((day, left));
    }
    Ok(people
        .iter()
        .map(|(person, today)| {
            let moves = moves.remove(person).unwrap_or_default();
            (*person, EntityHistory::new(*today, moves))
        })
        .collect())
}

/// The legal entity of each of `people` (employee, his legal entity of today) on `day`, by employee.
pub async fn entities_on(
    tx: &mut TenantTx,
    people: &[(Uuid, Uuid)],
    day: NaiveDate,
) -> Result<HashMap<Uuid, Uuid>, AppError> {
    let histories = histories_of(tx, people).await?;
    Ok(histories
        .into_iter()
        .map(|(person, history)| (person, history.on(day)))
        .collect())
}

/// [`entities_on`] of one.
pub async fn entity_on(
    tx: &mut TenantTx,
    person: &EmployeeFacts,
    day: NaiveDate,
) -> Result<Uuid, AppError> {
    let of = entities_on(tx, &[(person.id, person.legal_entity_id)], day).await?;
    Ok(of
        .get(&person.id)
        .copied()
        .unwrap_or(person.legal_entity_id))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 11, day).unwrap_or_default()
    }

    const A: Uuid = Uuid::from_u128(1);
    const B: Uuid = Uuid::from_u128(2);
    const C: Uuid = Uuid::from_u128(3);

    #[test]
    fn every_day_has_one_legal_entity() {
        let stayed = EntityHistory::new(A, Vec::new());
        assert_eq!(stayed.on(day(1)), A);
        assert_eq!(stayed.days_in(A, day(1), day(30)), Some((day(1), day(30))));
        assert_eq!(stayed.days_in(B, day(1), day(30)), None);

        // A until the 9th, B from the 10th, A again from the 20th.
        let back = EntityHistory::new(A, vec![(day(10), A), (day(20), B)]);
        let of: Vec<Uuid> = [1, 9, 10, 19, 20, 30].map(|d| back.on(day(d))).to_vec();
        assert_eq!(of, [A, A, B, B, A, A]);
        assert_eq!(back.days_in(B, day(1), day(30)), Some((day(10), day(19))));
        assert_eq!(back.days_in(A, day(1), day(30)), Some((day(1), day(30))));
        assert_eq!(back.between(day(1), day(9)), BTreeSet::from([A]));
        assert_eq!(back.between(day(9), day(10)), BTreeSet::from([A, B]));
        assert!(back.between(day(2), day(1)).is_empty());

        // Two moves on one day: the last one counts, and nobody was ever in between.
        let twice = EntityHistory::new(C, vec![(day(10), A), (day(10), B)]);
        assert_eq!((twice.on(day(9)), twice.on(day(10))), (A, C));
        assert_eq!(twice.between(day(1), day(30)), BTreeSet::from([A, C]));
    }
}
