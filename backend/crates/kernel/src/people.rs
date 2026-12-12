//! How a person is shown on a screen, shared by every module that returns people next to its own
//! records (Today board, approvals, roles, audit — card T-0140). Display names and the employee
//! code only: never identity numbers. The people module fills it; modules below it receive it
//! through a port.

use serde::Serialize;
use uuid::Uuid;

/// An employee as a list row shows him (no identity numbers).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EmployeeRef {
    pub id: Uuid,
    pub employee_code: String,
    pub full_name_ar: String,
    pub full_name_en: String,
}
