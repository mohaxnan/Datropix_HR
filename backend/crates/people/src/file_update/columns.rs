//! THE registry of what a file of many employees may show and change (card T-0151 S1): one line per column
//! with its code, its Arabic header, the field its problems are reported under, the right that shows it and the
//! single-employee writer that saves it. Adding a column = one line in [`columns!`], its value in
//! `current.rs` and its place in that writer's input in `apply.rs`.

use serde::{Deserialize, Serialize};

use crate::custom_fields::{CustomFieldCategory, Rights};
use crate::emergency::EmergencyRelationship;
use crate::payroll_details::SalaryDestination;

/// The single-employee endpoint a column is saved through.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Writer {
    /// `contact::update` (`people.employee.write`).
    Contact,
    /// `employees::update` (`people.employee.write`).
    Record,
    /// `home::update` (`people.personal.write`).
    Home,
    /// `emergency::create` / `emergency::update` of the contact to call first (`people.personal.write`).
    Emergency,
    /// `payroll_details::update` (`people.employee.write`).
    WherePaid,
}

impl Writer {
    pub(crate) const ALL: [Writer; 5] = [
        Writer::Contact,
        Writer::Record,
        Writer::Home,
        Writer::Emergency,
        Writer::WherePaid,
    ];

    /// The right its endpoint asks for, for the whole company.
    pub(crate) const fn may_write(self, rights: Rights) -> bool {
        match self {
            Writer::Contact | Writer::Record | Writer::WherePaid => {
                rights.may_write(CustomFieldCategory::Job)
            }
            Writer::Home | Writer::Emergency => rights.may_write(CustomFieldCategory::Personal),
        }
    }
}

/// Which right shows a column, beside reading the employee in the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Need {
    /// Whoever may read the employee in the list.
    List,
    /// `people.personal.read`.
    Personal,
    /// `people.employee.read` for the whole company: where the salary goes.
    Bank,
}

macro_rules! columns {
    ($($variant:ident = $code:literal, $field:literal, $header:literal, $width:literal, $need:ident, $writer:ident;)+) => {
        /// A column of the file that updates many employees. The codes are stable.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
        #[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
        #[serde(rename_all = "SCREAMING_SNAKE_CASE")]
        pub enum FileUpdateColumn { $($variant),+ }

        impl FileUpdateColumn {
            /// In the order of the file; the position is the bit of the column in a row stamp.
            pub const ALL: &'static [FileUpdateColumn] = &[$(FileUpdateColumn::$variant),+];

            pub const fn code(self) -> &'static str {
                match self { $(FileUpdateColumn::$variant => $code),+ }
            }

            /// The field a problem of this column is reported under: the name the single-employee endpoint uses.
            pub const fn field(self) -> &'static str {
                match self { $(FileUpdateColumn::$variant => $field),+ }
            }

            /// The Arabic header of the column in the file.
            pub const fn header_ar(self) -> &'static str {
                match self { $(FileUpdateColumn::$variant => $header),+ }
            }

            pub(crate) const fn width(self) -> f64 {
                match self { $(FileUpdateColumn::$variant => $width),+ }
            }

            pub(crate) const fn need(self) -> Need {
                match self { $(FileUpdateColumn::$variant => Need::$need),+ }
            }

            pub(crate) const fn writer(self) -> Writer {
                match self { $(FileUpdateColumn::$variant => Writer::$writer),+ }
            }
        }
    };
}

columns! {
    WorkEmail = "WORK_EMAIL", "work_email", "بريد العمل", 30.0, List, Contact;
    WorkPhone = "WORK_PHONE", "work_phone", "هاتف العمل", 18.0, List, Contact;
    WorkPhoneExtension = "WORK_PHONE_EXTENSION", "work_phone_extension", "التحويلة", 10.0, List, Contact;
    Mobile = "MOBILE", "mobile", "الجوال", 18.0, Personal, Record;
    PersonalEmail = "PERSONAL_EMAIL", "personal_email", "البريد الشخصي", 30.0, Personal, Home;
    AddressBuildingNo = "ADDRESS_BUILDING_NO", "national_address.building_no", "العنوان الوطني: رقم المبنى", 14.0, Personal, Home;
    AddressStreet = "ADDRESS_STREET", "national_address.street", "العنوان الوطني: الشارع", 26.0, Personal, Home;
    AddressDistrict = "ADDRESS_DISTRICT", "national_address.district", "العنوان الوطني: الحي", 20.0, Personal, Home;
    AddressCity = "ADDRESS_CITY", "national_address.city", "العنوان الوطني: المدينة", 18.0, Personal, Home;
    AddressPostalCode = "ADDRESS_POSTAL_CODE", "national_address.postal_code", "العنوان الوطني: الرمز البريدي", 14.0, Personal, Home;
    AddressAdditionalNo = "ADDRESS_ADDITIONAL_NO", "national_address.additional_no", "العنوان الوطني: الرقم الإضافي", 14.0, Personal, Home;
    AddressShort = "ADDRESS_SHORT", "national_address.short_address", "العنوان الوطني المختصر", 16.0, Personal, Home;
    EmergencyName = "EMERGENCY_NAME", "emergency_contact.name", "جهة اتصال الطوارئ: الاسم", 28.0, Personal, Emergency;
    EmergencyRelationship = "EMERGENCY_RELATIONSHIP", "emergency_contact.relationship", "جهة اتصال الطوارئ: صلة القرابة", 18.0, Personal, Emergency;
    EmergencyPhone = "EMERGENCY_PHONE", "emergency_contact.phone", "جهة اتصال الطوارئ: الهاتف", 18.0, Personal, Emergency;
    Iban = "IBAN", "iban", "الآيبان", 30.0, Bank, Record;
    SalaryDestination = "SALARY_DESTINATION", "salary_destination", "طريقة صرف الراتب", 22.0, Bank, WherePaid;
    PayrollCardNumber = "PAYROLL_CARD_NUMBER", "payroll_card_number", "رقم بطاقة الرواتب", 26.0, Bank, WherePaid;
    ForeignAccount = "FOREIGN_ACCOUNT", "foreign_account", "الحساب البنكي الخارجي", 38.0, Bank, WherePaid;
    ForeignBankBic = "FOREIGN_BANK_BIC", "foreign_bank_bic", "رمز سويفت للبنك الخارجي", 16.0, Bank, WherePaid;
    ForeignBankName = "FOREIGN_BANK_NAME", "foreign_bank_name", "اسم البنك الخارجي", 28.0, Bank, WherePaid;
}

/// The words a cell of a column with a closed list may hold: the code and its Arabic word.
pub(crate) type Words = &'static [(&'static str, &'static str)];

const RELATIONSHIPS: Words = &[
    ("SPOUSE", "زوج / زوجة"),
    ("PARENT", "والد / والدة"),
    ("SIBLING", "أخ / أخت"),
    ("CHILD", "ابن / ابنة"),
    ("RELATIVE", "قريب"),
    ("FRIEND", "صديق"),
    ("OTHER", "أخرى"),
];

const DESTINATIONS: Words = &[
    ("BANK_ACCOUNT_KSA", "حساب بنكي سعودي"),
    ("PAYROLL_CARD", "بطاقة رواتب"),
    ("FOREIGN_BANK_ACCOUNT", "حساب بنكي خارجي"),
    ("CASH", "نقدًا"),
];

impl FileUpdateColumn {
    pub fn of_code(code: &str) -> Option<FileUpdateColumn> {
        FileUpdateColumn::ALL
            .iter()
            .copied()
            .find(|column| column.code() == code)
    }

    /// The position in [`FileUpdateColumn::ALL`].
    pub(crate) fn index(self) -> usize {
        self as usize
    }

    pub(crate) fn bit(self) -> u32 {
        1 << self.index()
    }

    /// A change of it changes where money goes: listed apart in the preview.
    pub const fn sensitive(self) -> bool {
        matches!(self.need(), Need::Bank)
    }

    /// Stored sealed and shown only masked (last 4 characters), in the file and in the preview.
    pub const fn masked(self) -> bool {
        matches!(
            self,
            FileUpdateColumn::Iban
                | FileUpdateColumn::PayrollCardNumber
                | FileUpdateColumn::ForeignAccount
        )
    }

    /// The closed list of the column, if it has one (the value is the code).
    pub(crate) const fn words(self) -> Option<Words> {
        match self {
            FileUpdateColumn::EmergencyRelationship => Some(RELATIONSHIPS),
            FileUpdateColumn::SalaryDestination => Some(DESTINATIONS),
            _ => None,
        }
    }

    pub(crate) fn may_read(self, rights: Rights, whole_company: bool) -> bool {
        match self.need() {
            Need::List => true,
            Need::Personal => rights.may_read(CustomFieldCategory::Personal),
            Need::Bank => whole_company,
        }
    }

    /// Whether an empty value is something the file lacks. A number of another way of paying is not, and neither is
    /// an extension.
    pub(crate) fn lacking(self, destination: Option<SalaryDestination>) -> bool {
        let paid = |wanted: SalaryDestination| destination == Some(wanted);
        match self {
            FileUpdateColumn::WorkPhoneExtension | FileUpdateColumn::SalaryDestination => false,
            FileUpdateColumn::Iban => paid(SalaryDestination::BankAccountKsa),
            FileUpdateColumn::PayrollCardNumber => paid(SalaryDestination::PayrollCard),
            FileUpdateColumn::ForeignAccount
            | FileUpdateColumn::ForeignBankBic
            | FileUpdateColumn::ForeignBankName => paid(SalaryDestination::ForeignBankAccount),
            _ => true,
        }
    }
}

pub(crate) fn relationship_of(code: &str) -> Option<EmergencyRelationship> {
    EmergencyRelationship::from_db(code).ok()
}

pub(crate) fn destination_of(code: &str) -> Option<SalaryDestination> {
    SalaryDestination::from_db(code).ok()
}

/// A set of columns as the bits of their positions.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct ColumnSet(pub u32);

impl ColumnSet {
    pub(crate) fn of(columns: &[FileUpdateColumn]) -> ColumnSet {
        ColumnSet(columns.iter().fold(0, |bits, column| bits | column.bit()))
    }

    /// `None` for a bit that is no column.
    pub(crate) fn from_bits(bits: u32) -> Option<ColumnSet> {
        (bits != 0 && bits >> FileUpdateColumn::ALL.len() == 0).then_some(ColumnSet(bits))
    }

    pub(crate) fn has(self, column: FileUpdateColumn) -> bool {
        self.0 & column.bit() != 0
    }

    pub(crate) fn with(self, other: ColumnSet) -> ColumnSet {
        ColumnSet(self.0 | other.0)
    }

    pub(crate) fn columns(self) -> impl Iterator<Item = FileUpdateColumn> {
        FileUpdateColumn::ALL
            .iter()
            .copied()
            .filter(move |column| self.has(*column))
    }

    pub(crate) fn writes(self, writer: Writer) -> bool {
        self.columns().any(|column| column.writer() == writer)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn codes_fields_and_headers_are_unique_and_found_again() {
        let all = FileUpdateColumn::ALL;
        assert!(all.len() <= 32, "a row stamp holds 32 columns");
        for (index, column) in all.iter().enumerate() {
            assert_eq!(column.index(), index);
            assert_eq!(FileUpdateColumn::of_code(column.code()), Some(*column));
        }
        let unique = |of: fn(&FileUpdateColumn) -> &'static str| {
            all.iter().map(of).collect::<HashSet<_>>().len() == all.len()
        };
        assert!(unique(|c| c.code()));
        assert!(unique(|c| c.field()));
        assert!(unique(|c| c.header_ar()));
        assert_eq!(FileUpdateColumn::of_code("SALARY"), None);
    }

    #[test]
    fn the_code_is_the_serialized_name() {
        for column in FileUpdateColumn::ALL {
            assert_eq!(
                serde_json::to_value(column).unwrap(),
                serde_json::Value::from(column.code())
            );
        }
    }

    #[test]
    fn closed_lists_hold_every_stored_word() {
        for (code, _) in RELATIONSHIPS {
            assert!(relationship_of(code).is_some(), "{code}");
        }
        for (code, _) in DESTINATIONS {
            assert!(destination_of(code).is_some(), "{code}");
        }
        assert_eq!(RELATIONSHIPS.len(), 7);
        assert_eq!(DESTINATIONS.len(), 4);
    }

    #[test]
    fn where_money_goes_is_sensitive_and_its_numbers_are_masked() {
        for column in FileUpdateColumn::ALL {
            assert_eq!(column.sensitive(), column.need() == Need::Bank);
            if column.masked() {
                assert!(column.sensitive(), "{}", column.code());
            }
        }
        assert!(FileUpdateColumn::Iban.sensitive());
        assert!(!FileUpdateColumn::Mobile.sensitive());
    }

    #[test]
    fn a_number_of_another_way_of_paying_is_not_lacking() {
        use SalaryDestination::{BankAccountKsa, PayrollCard};
        assert!(FileUpdateColumn::Iban.lacking(Some(BankAccountKsa)));
        assert!(!FileUpdateColumn::Iban.lacking(Some(PayrollCard)));
        assert!(FileUpdateColumn::PayrollCardNumber.lacking(Some(PayrollCard)));
        assert!(!FileUpdateColumn::ForeignAccount.lacking(Some(BankAccountKsa)));
        assert!(!FileUpdateColumn::WorkPhoneExtension.lacking(None));
        assert!(FileUpdateColumn::Mobile.lacking(None));
    }

    #[test]
    fn a_set_keeps_the_order_of_the_file_and_refuses_unknown_bits() {
        let set = ColumnSet::of(&[FileUpdateColumn::Iban, FileUpdateColumn::WorkEmail]);
        assert_eq!(
            set.columns().collect::<Vec<_>>(),
            [FileUpdateColumn::WorkEmail, FileUpdateColumn::Iban]
        );
        assert!(set.writes(Writer::Record) && !set.writes(Writer::Home));
        assert_eq!(ColumnSet::from_bits(set.0), Some(set));
        assert_eq!(ColumnSet::from_bits(0), None);
        assert_eq!(ColumnSet::from_bits(1 << 31), None);
    }
}
