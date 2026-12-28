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
//! An issued letter stores the classes it was printed with (`hr_letters.field_classes`, T-0176 S2),
//! so later edits of the wording never change who may open it. A letter that is not issued yet
//! (and one issued before S2) follows the current wording of its kind and language.

use std::collections::hash_map::Entry;
use std::collections::{BTreeSet, HashMap};

use access::{Caller, Grants, Permission, Target};
use approvals::money::PAYROLL_READ;
use db::TenantTx;
use kernel::AppError;
use serde::{Deserialize, Serialize};
use sqlx::Row;
use uuid::Uuid;

use crate::catalog::PlaceholderClass;
use crate::letters::Letter;
use crate::{Language, LetterType, query_failed, templates};

/// A class of data a letter prints that `letters.letter.read` alone does not open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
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

    /// The value stored in `hr_letters.field_classes`.
    pub const fn code(self) -> &'static str {
        match self {
            FieldClass::Pay => "PAY",
            FieldClass::Id => "ID",
            FieldClass::Personal => "PERSONAL",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        match code {
            "PAY" => Some(FieldClass::Pay),
            "ID" => Some(FieldClass::Id),
            "PERSONAL" => Some(FieldClass::Personal),
            _ => None,
        }
    }

    /// The protected class of a catalog class; `None` for data any letter reader may see.
    pub const fn of_class(class: PlaceholderClass) -> Option<Self> {
        match class {
            PlaceholderClass::Pay => Some(FieldClass::Pay),
            PlaceholderClass::Id => Some(FieldClass::Id),
            PlaceholderClass::Personal => Some(FieldClass::Personal),
            PlaceholderClass::Employee
            | PlaceholderClass::Company
            | PlaceholderClass::Letter
            | PlaceholderClass::Request => None,
        }
    }

    /// The class of a placeholder key; `None` for data any letter reader may see. A `salary.*`
    /// key outside the catalog still counts as pay (fail closed).
    pub fn of_placeholder(key: &str) -> Option<Self> {
        if key.starts_with("salary.") {
            return Some(FieldClass::Pay);
        }
        crate::catalog::class_of(key).and_then(Self::of_class)
    }
}

/// The classes a letter of the kind `kind_code` prints with the wording `text` (header, title,
/// body and footer joined). The built-in salary letters print pay whatever their wording says.
pub fn classes_of(kind_code: &str, text: &str) -> BTreeSet<FieldClass> {
    let mut classes: BTreeSet<FieldClass> = templates::tokens(text)
        .iter()
        .filter_map(|key| FieldClass::of_placeholder(key))
        .collect();
    if LetterType::from_db(kind_code).is_some_and(LetterType::shows_salary) {
        classes.insert(FieldClass::Pay);
    }
    classes
}

/// The caller's reach over protected letters, read once per request.
pub(crate) struct ClassView {
    own: Option<Uuid>,
    rights: HashMap<FieldClass, Grants>,
    /// The classes of the current wording of each (kind code, language) of the company.
    printed: HashMap<(String, Language), BTreeSet<FieldClass>>,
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
        // The head rows of the built-in letters first (a company whose versions were not written
        // yet), then the current version of every kind, which wins.
        let rows = sqlx::query(
            "SELECT letter_type AS kind_code, language, title || E'\\n' || body AS wording, 0 AS rank \
             FROM letter_templates WHERE tenant_id = $1 \
             UNION ALL \
             SELECT v.kind_code, v.language, concat_ws(E'\\n', v.header, v.title, v.body, v.footer), 1 \
             FROM letter_template_versions v WHERE v.tenant_id = $1 AND v.version_no = ( \
                 SELECT max(m.version_no) FROM letter_template_versions m WHERE m.tenant_id = v.tenant_id \
                    AND m.kind_code = v.kind_code AND m.language = v.language) \
             ORDER BY rank",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .fetch_all(&mut **tx)
        .await
        .map_err(query_failed("read letter wording classes"))?;
        let mut printed = HashMap::new();
        for row in &rows {
            let decoded = (|| -> Result<_, sqlx::Error> {
                let kind_code: String = row.try_get("kind_code")?;
                let language: String = row.try_get("language")?;
                let wording: String = row.try_get("wording")?;
                Ok((kind_code, language, wording))
            })()
            .map_err(query_failed("decode letter wording classes"))?;
            let (kind_code, language, wording) = decoded;
            if let Some(language) = Language::from_db(&language) {
                let classes = classes_of(&kind_code, &wording);
                printed.insert((kind_code, language), classes);
            }
        }
        Ok(Self {
            own,
            rights,
            printed,
        })
    }

    /// The classes `letter` prints: the ones stored when it was issued, otherwise those of the
    /// current wording (the salary types print `PAY` even without a wording row).
    pub(crate) fn classes(&self, letter: &Letter) -> BTreeSet<FieldClass> {
        if let Some(stored) = &letter.stored_classes {
            return stored.clone();
        }
        self.printed
            .get(&(letter.letter_type.clone(), letter.language))
            .cloned()
            .unwrap_or_else(|| classes_of(&letter.letter_type, ""))
    }

    /// Is `employee` the caller himself?
    pub(crate) fn is_own(&self, employee: Uuid) -> bool {
        self.own == Some(employee)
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
        self.holds(tx, caller, letter.employee_id, &classes, subjects)
            .await
    }

    /// Does the caller hold, on `employee`, the right of every class in `classes`? Always true
    /// for the caller's own employee and for no class.
    pub(crate) async fn holds(
        &self,
        tx: &mut TenantTx,
        caller: &Caller<'_>,
        employee: Uuid,
        classes: &BTreeSet<FieldClass>,
        subjects: &mut SubjectCache,
    ) -> Result<bool, AppError> {
        if classes.is_empty() || self.is_own(employee) {
            return Ok(true);
        }
        for class in classes {
            let Some(grants) = self.rights.get(class) else {
                return Ok(false);
            };
            if grants.has_all() {
                continue;
            }
            if grants.is_empty() {
                return Ok(false);
            }
            let Some(target) = subjects.target(tx, employee).await? else {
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
                "EXPERIENCE",
                "{{employee.name}} since {{employee.hire_date}}"
            ),
            BTreeSet::new()
        );
        assert_eq!(
            classes_of("EXPERIENCE", "paid {{ salary.total }}"),
            BTreeSet::from([FieldClass::Pay])
        );
        for letter_type in LetterType::ALL {
            assert_eq!(
                classes_of(letter_type.db_value(), "").contains(&FieldClass::Pay),
                letter_type.shows_salary()
            );
        }
        assert_eq!(FieldClass::Pay.right(), PAYROLL_READ);
        assert_eq!(FieldClass::Personal.right(), people::PERSONAL_READ);
    }

    #[test]
    fn a_company_kind_prints_the_classes_of_its_fields() {
        assert_eq!(
            classes_of(
                "co_training",
                "{{employee.name}} {{request.course}} {{letter.date.hijri}}"
            ),
            BTreeSet::new()
        );
        assert_eq!(
            classes_of("co_bank", "{{salary.basic}} {{employee.name}}"),
            BTreeSet::from([FieldClass::Pay])
        );
        // A salary key the catalog does not know still closes the letter.
        assert_eq!(
            classes_of("co_bank", "{{salary.future_field}}"),
            BTreeSet::from([FieldClass::Pay])
        );
        for class in [FieldClass::Pay, FieldClass::Id, FieldClass::Personal] {
            assert_eq!(FieldClass::from_code(class.code()), Some(class));
            assert_eq!(serde_json::to_value(class).unwrap(), class.code());
        }
        assert_eq!(FieldClass::from_code("EMPLOYEE"), None);
    }
}
