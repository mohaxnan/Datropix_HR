//! How many requests of a list are in each state (T-0298), for the chips above it.

use kernel::AppError;
use serde::Serialize;

use crate::requests::RequestStatus;

/// How many requests are in each state, for the chips above a list.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RequestStatusCounts {
    pub all: i64,
    pub in_approval: i64,
    pub approved: i64,
    pub rejected: i64,
    pub returned: i64,
    pub cancelled: i64,
}

impl RequestStatusCounts {
    /// From one row per state that occurs.
    pub(crate) fn of(rows: Vec<(String, i64)>) -> Result<Self, AppError> {
        let mut counts = RequestStatusCounts::default();
        for (status, count) in rows {
            let of = match RequestStatus::from_db(&status) {
                RequestStatus::InApproval => &mut counts.in_approval,
                RequestStatus::Approved => &mut counts.approved,
                RequestStatus::Rejected => &mut counts.rejected,
                RequestStatus::Returned => &mut counts.returned,
                RequestStatus::Cancelled => &mut counts.cancelled,
            };
            *of = of.checked_add(count).ok_or_else(AppError::internal)?;
            counts.all = counts
                .all
                .checked_add(count)
                .ok_or_else(AppError::internal)?;
        }
        Ok(counts)
    }
}
