//! Who may open a letter that prints protected data (issue
//! `reports/issues/2026-12-21_1700_letters-manager-reads-salary-pdf.md`; the early part of T-0176
//! rule L4).
//!
//! `letters.letter.read` alone is held by managers with team scope, so it may not open a letter
//! that prints the salary. A letter carries the [`FieldClass`]es of what it prints: `PAY` for the
//! salary letter types and for any template (of the letter's type and language) with a `salary.*`
//! placeholder. Besides the employee himself, a reader needs the matching right on that employee
//! (`PAY` → `payroll.run.read`, the right of the pay tab; `ID` / `PERSONAL` →
//! `people.personal.read`). Anyone else gets 404 on the letter and does not see it in lists.
//!
//! Not yet: the classes are not stored on the issued letter, so they follow the CURRENT template
//! (T-0176 S2 stores `field_classes` at issue time).

use std::collections::hash_map::Entry;
use std::collections::{BTreeSet, HashMap};

use access::{Caller, Grants, Permission, Target};
use approvals::money::PAYROLL_READ;
use db::TenantTx;
use kernel::AppError;
use serde::Serialize;
use sqlx::Row;
use uuid::Uuid;

use crate::letters::Letter;
use crate::{Language, LetterType, query_failed, templates};

/// A class of data a letter prints that `letters.letter.read` alone does not open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum FieldClass {
    /// Salary figures.
    Pay,
    /// Identity numbers (national ID / iqama, passport).
    Id,
    /// Personal data (birth date, personal custom fields).
    Personal,
}

impl FieldClass {
    /// The right a reader other than the employee needs on the employee.
    pub const fn right(self) -> Permission {
        match self {
            FieldClass::Pay => PAYROLL_READ,
            FieldClass::Id | FieldClass::Personal => people::PERSONAL_READ,
        }
    }

    /// The class of a placeholder key; `None` for data any letter reader may see.
    pub fn of_placeholder(key: &str) -> Option<Self> {
        key.starts_with("salary.").then_some(FieldClass::Pay)
    }
}

/// The classes a letter of `letter_type` prints with the template text `text` (title + body).
pub fn classes_of(letter_type: LetterType, text: &str) -> BTreeSet<FieldClass> {
    let mut classes: BTreeSet<FieldClass> = templates::tokens(text)
        .iter()
        .filter_map(|key| FieldClass::of_placeholder(key))
        .collect();
    if letter_type.shows_salary() {
        classes.insert(FieldClass::Pay);
    }
    classes
}

/// The caller's reach over protected letters, read once per request.
pub(crate) struct ClassView {
    own: Option<Uuid>,
    rights: HashMap<FieldClass, Grants>,
    /// The classes of each (type, language) template of the company.
    printed: HashMap<(LetterType, Language), BTreeSet<FieldClass>>,
}

impl ClassView {
    pub(crate) async fn of(tx: &mut TenantTx, caller: &Caller<'_>) -> Result<Self, AppError> {
        let own =
            people::directory::employee_of_membership(tx, caller.principal.membership_id).await?;
        let mut rights = HashMap::new();
        for class in [FieldClass::Pay, FieldClass::Id, FieldClass::Personal] {
            // Not `Caller::grants`: holding it nowhere is an answer here, not a 403.
            let grants = caller
                .access
                .grants(tx, &caller.principal, class.right())
                .await?;
            rights.insert(class, grants);
        }
        let rows = sqlx::query(
            "SELECT letter_type, language, title, body FROM letter_templates WHERE tenant_id = $1",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .fetch_all(&mut **tx)
        .await
        .map_err(query_failed("read letter template classes"))?;
        let mut printed = HashMap::new();
        for row in &rows {
            let decoded = (|| -> Result<_, sqlx::Error> {
                let letter_type: String = row.try_get("letter_type")?;
                let language: String = row.try_get("language")?;
                let title: String = row.try_get("title")?;
                let body: String = row.try_get("body")?;
                Ok((letter_type, language, format!("{title}\n{body}")))
            })()
            .map_err(query_failed("decode letter template classes"))?;
            let (letter_type, language, text) = decoded;
            if let (Some(letter_type), Some(language)) = (
                LetterType::from_db(&letter_type),
                Language::from_db(&language),
            ) {
                printed.insert((letter_type, language), classes_of(letter_type, &text));
            }
        }
        Ok(Self {
            own,
            rights,
            printed,
        })
    }

    /// The classes `letter` prints (the salary types print `PAY` even without a template row).
    pub(crate) fn classes(&self, letter: &Letter) -> BTreeSet<FieldClass> {
        self.printed
            .get(&(letter.letter_type, letter.language))
            .cloned()
            .unwrap_or_else(|| classes_of(letter.letter_type, ""))
    }

    /// May the caller (who already holds `letters.letter.read` on the employee) see `letter`?
    pub(crate) async fn may_open(
        &self,
        tx: &mut TenantTx,
        caller: &Caller<'_>,
        letter: &Letter,
        subjects: &mut SubjectCache,
    ) -> Result<bool, AppError> {
        let classes = self.classes(letter);
        if classes.is_empty() || self.own == Some(letter.employee_id) {
            return Ok(true);
        }
        for class in classes {
            let Some(grants) = self.rights.get(&class) else {
                return Ok(false);
            };
            if grants.has_all() {
                continue;
            }
            if grants.is_empty() {
                return Ok(false);
            }
            let Some(target) = subjects.target(tx, letter.employee_id).await? else {
                return Ok(false);
            };
            if !grants.covers(&caller.principal, target) {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

/// The access subject of each employee, looked up once per request.
#[derive(Default)]
pub(crate) struct SubjectCache(HashMap<Uuid, Option<Target>>);

impl SubjectCache {
    async fn target(
        &mut self,
        tx: &mut TenantTx,
        employee: Uuid,
    ) -> Result<Option<&Target>, AppError> {
        if let Entry::Vacant(slot) = self.0.entry(employee) {
            let subject = people::directory::subject_of_employee(tx, employee).await?;
            slot.insert(subject.map(Target::Subject));
        }
        Ok(self.0.get(&employee).and_then(Option::as_ref))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn salary_placeholders_and_salary_types_print_pay() {
        assert_eq!(
            classes_of(
                LetterType::Experience,
                "{{employee.name}} since {{employee.hire_date}}"
            ),
            BTreeSet::new()
        );
        assert_eq!(
            classes_of(LetterType::Experience, "paid {{ salary.total }}"),
            BTreeSet::from([FieldClass::Pay])
        );
        for letter_type in LetterType::ALL {
            assert_eq!(
                classes_of(letter_type, "").contains(&FieldClass::Pay),
                letter_type.shows_salary()
            );
        }
        assert_eq!(FieldClass::Pay.right(), PAYROLL_READ);
        assert_eq!(FieldClass::Personal.right(), people::PERSONAL_READ);
    }
}
