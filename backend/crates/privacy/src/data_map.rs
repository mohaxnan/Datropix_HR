//! The data map (spec ux/04 §3; card T-0242 §4): every piece of personal data the self-punch keeps, why, on which
//! legal basis (PDPL note §2, a non-legal reading; Counsel C1–C3 open), how long and what happens at the end. This is
//! the seed the privacy center reads; the employee privacy-policy template gains one line generated from it
//! ([`policy_line`], PDPL L 12). Recipients are always the HR staff of the employee's own company, and every row is
//! stored in the Kingdom.

use serde::Serialize;

/// Class of a field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DataClass {
    /// Personal data.
    Pii,
    /// A secret that protects an account or a device (not shown to anyone).
    Security,
}

/// PDPL legal basis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LegalBasis {
    /// L 6(2): needed to carry out the employment contract.
    Contract,
    /// L 6(4) + IR 16: the employer's legitimate interest.
    LegitimateInterest,
    /// A duty of the employer under a law.
    LegalObligation,
}

/// How long a field is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Retention {
    /// The company setting `time.punch.position.retention_days` (30–180, default 180).
    PunchPositionRetentionDays,
    /// As long as the attendance records.
    AsAttendanceRecords,
    /// While the device row exists.
    WhileDeviceExists,
}

/// What happens at the end of the retention.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EndAction {
    /// Deleted by the retention job; an active legal hold skips it.
    DeleteUnlessHeld,
    /// Follows the attendance record it belongs to.
    AsAttendanceRecords,
    /// Goes with its row.
    WithTheRow,
}

/// One row of the data map.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct DataMapRow {
    /// `table.column[/column…]`.
    pub entity_field: &'static str,
    pub class: DataClass,
    pub purpose_ar: &'static str,
    pub purpose_en: &'static str,
    pub basis: LegalBasis,
    pub retention: Retention,
    pub action: EndAction,
    pub recipients_en: &'static str,
    pub stored_in_ksa: bool,
}

const HR_OF_THE_COMPANY: &str = "Authorised HR staff of the employee's company";

/// The rows of the self-punch (card T-0242 §4).
pub const SELF_PUNCH_ROWS: [DataMapRow; 5] = [
    DataMapRow {
        entity_field: "time_punch_positions.latitude/longitude",
        class: DataClass::Pii,
        purpose_ar: "التحقق من تسجيل حضور خارج نطاق مواقع العمل ومنع التلاعب",
        purpose_en: "Verify an exceptional punch, prevent attendance fraud",
        basis: LegalBasis::LegitimateInterest,
        retention: Retention::PunchPositionRetentionDays,
        action: EndAction::DeleteUnlessHeld,
        recipients_en: HR_OF_THE_COMPANY,
        stored_in_ksa: true,
    },
    DataMapRow {
        entity_field: "time_punches.location_verdict/work_location_id/distance_m/flags",
        class: DataClass::Pii,
        purpose_ar: "سجل الحضور في مكان العمل",
        purpose_en: "Attendance record at the place of work",
        basis: LegalBasis::Contract,
        retention: Retention::AsAttendanceRecords,
        action: EndAction::AsAttendanceRecords,
        recipients_en: HR_OF_THE_COMPANY,
        stored_in_ksa: true,
    },
    DataMapRow {
        entity_field: "time_punches.device_id/time_devices.label/platform/last_seen_on",
        class: DataClass::Pii,
        purpose_ar: "جوال واحد لكل موظف لتسجيل الحضور",
        purpose_en: "One phone per employee for punches",
        basis: LegalBasis::Contract,
        retention: Retention::AsAttendanceRecords,
        action: EndAction::AsAttendanceRecords,
        recipients_en: HR_OF_THE_COMPANY,
        stored_in_ksa: true,
    },
    DataMapRow {
        entity_field: "time_devices.key_hash",
        class: DataClass::Security,
        purpose_ar: "ربط الجهاز",
        purpose_en: "Device binding",
        basis: LegalBasis::Contract,
        retention: Retention::WhileDeviceExists,
        action: EndAction::WithTheRow,
        recipients_en: "Nobody (only compared by the system)",
        stored_in_ksa: true,
    },
    DataMapRow {
        entity_field: "privacy_notice_acks.*",
        class: DataClass::Pii,
        purpose_ar: "إثبات إبلاغ الموظف بإشعار الخصوصية",
        purpose_en: "Proof the IR 4 notice was given",
        basis: LegalBasis::LegalObligation,
        retention: Retention::AsAttendanceRecords,
        action: EndAction::AsAttendanceRecords,
        recipients_en: HR_OF_THE_COMPANY,
        stored_in_ksa: true,
    },
];

/// The line of the employee privacy-policy template generated from the position row, in Arabic and English, with
/// the company's retention period.
pub fn policy_line(retention_days: u16) -> (String, String) {
    let row = &SELF_PUNCH_ROWS[0];
    (
        format!(
            "إحداثيات تسجيل الحضور خارج نطاق مواقع العمل: الغرض {}، وتُحفظ {retention_days} يوماً ثم تُحذف ما لم ترتبط بقضية مفتوحة، ويطّلع عليها موظفو الموارد البشرية المخوّلون فقط، وتُحفظ داخل المملكة.",
            row.purpose_ar
        ),
        format!(
            "Coordinates of a punch outside the work locations: purpose: {}; kept {retention_days} days, then deleted unless tied to an open case; seen only by authorised HR staff; stored in Saudi Arabia.",
            row.purpose_en.to_lowercase()
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coordinates_are_legitimate_interest_and_deleted_unless_held() {
        let position = SELF_PUNCH_ROWS
            .iter()
            .find(|row| row.entity_field.starts_with("time_punch_positions."));
        assert!(
            position.is_some_and(|row| row.basis == LegalBasis::LegitimateInterest
                && row.action == EndAction::DeleteUnlessHeld
                && row.retention == Retention::PunchPositionRetentionDays)
        );
        assert!(SELF_PUNCH_ROWS.iter().all(|row| row.stored_in_ksa));
        assert!(
            SELF_PUNCH_ROWS
                .iter()
                .filter(|row| row.basis == LegalBasis::LegitimateInterest)
                .count()
                == 1
        );
    }

    #[test]
    fn the_policy_line_names_the_company_period() {
        let (ar, en) = policy_line(90);
        assert!(ar.contains("90"));
        assert!(en.contains("kept 90 days"));
    }
}
