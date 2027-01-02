import type { Schemas } from '@datropix/api-client';

/** Leave shapes — the T-0118 contract (`contracts/openapi.yaml`, generated client). */
export type LeaveType = Schemas['LeaveType'];
export type LeaveTypeVersionInput = Schemas['LeaveTypeVersionInput'];
/** T-0248: the company's own type (version 1), the law's minimum of a statutory one, who may ask. */
export type LeaveTypeCreateInput = Schemas['LeaveTypeCreateInput'];
export type LeaveTypeFloor = Schemas['LeaveTypeFloor'];
export type LeaveOrigin = Schemas['LeaveOrigin'];
export type EventRule = Schemas['EventRule'];
export type LeaveAudience = Schemas['Audience'];
/** T-0248 S4: `GET /v1/leave/me` — the caller's employee and the types he may ask for himself. */
export type MyLeave = Schemas['MyLeave'];
export type RequestableLeaveType = Schemas['RequestableLeaveType'];
export type LeaveBalance = Schemas['LeaveBalance'];
export type BalanceList = Schemas['BalanceList'];
export type BalanceAdjustmentInput = Schemas['BalanceAdjustmentInput'];
export type LeaveRequest = Schemas['LeaveRequest'];
export type LeaveRequestInput = Schemas['LeaveRequestInput'];
/** T-0221: what taking back an approved leave would do, and how it was taken back. */
export type LeaveCancellationPreview = Schemas['LeaveCancellationPreview'];
export type LeaveCancellation = Schemas['LeaveCancellation'];
export type LeavePayRun = Schemas['LeavePayRun'];
/** T-0153: changing an approved leave through its own approval. */
export type LeaveChange = Schemas['LeaveChange'];
export type LeaveChangeInput = Schemas['LeaveChangeInput'];
export type LeaveChangeKind = Schemas['LeaveChangeKind'];
export type LeaveChangePreview = Schemas['LeaveChangePreview'];
export type LeaveChangeSheet = Schemas['LeaveChangeSheet'];
export type LeaveNotBack = Schemas['LeaveNotBack'];
/** What everyone who sees a request is told about its paper (T-0208). */
export type LeavePaper = Schemas['LeavePaper'];
export type LeaveStatus = Schemas['LeaveStatus'];
/** One leave on the team calendar (T-0254 S5): the person and the type by name, as the server sends them to this reader. */
export type LeaveCalendarEntry = Schemas['LeaveCalendarEntry'];
export type Holiday = Schemas['Holiday'];
export type HolidayInput = Schemas['HolidayInput'];
export type HolidayEdit = Schemas['HolidayEdit'];
export type HolidayTouchedLeave = Schemas['HolidayTouchedLeave'];
export type HolidayScope = Schemas['HolidayScope'];
export type HolidayStatus = Schemas['HolidayStatus'];
export type DayCountResult = Schemas['DayCountResult'];
export type BalanceRule = Schemas['BalanceRule'];
export type DayCount = Schemas['DayCount'];
export type PayTier = Schemas['PayTier'];
/** T-0252 S1: the company's annual entitlements, each employee's dated one, and the recalculation. */
export type LeaveEntitlement = Schemas['LeaveEntitlement'];
export type LeaveEntitlementInput = Schemas['LeaveEntitlementInput'];
export type LeaveEntitlementUpgrade = Schemas['LeaveEntitlementUpgrade'];
export type EmployeeEntitlement = Schemas['EmployeeEntitlement'];
export type EmployeeEntitlementList = Schemas['EmployeeEntitlementList'];
export type EmployeeEntitlementInput = Schemas['EmployeeEntitlementInput'];
export type EntitlementTerms = Schemas['EntitlementTerms'];
export type LeaveEntitlementRecalculationInput = Schemas['LeaveEntitlementRecalculationInput'];
export type LeaveEntitlementRecalculation = Schemas['LeaveEntitlementRecalculation'];
export type LeaveEntitlementChange = Schemas['LeaveEntitlementChange'];
export type LeaveEntitlementRefusal = Schemas['LeaveEntitlementRefusal'];
// T-0252 S3: leave (balance) years and their written year ends.
export type BalanceYear = Schemas['BalanceYear'];
export type EmployeeBalanceYear = Schemas['EmployeeBalanceYear'];
export type EmployeeBalanceYearInput = Schemas['EmployeeBalanceYearInput'];
export type LeaveYearEndLine = Schemas['LeaveYearEndLine'];
export type LeaveYearEndCorrectionInput = Schemas['LeaveYearEndCorrectionInput'];
export type LeaveYearEndRule = Schemas['LeaveYearEndRule'];
export type LeaveAvailability = Schemas['LeaveAvailability'];

export const LEAVE_STATUSES: readonly LeaveStatus[] = ['PENDING', 'APPROVED', 'REJECTED', 'CANCELLED'];
export const BALANCE_RULES: readonly BalanceRule[] = ['ACCRUAL', 'SICK_TIERS', 'NONE'];
export const DAY_COUNTS: readonly DayCount[] = ['WORKING', 'CALENDAR'];
export const EVENT_RULES: readonly EventRule[] = ['NONE', 'OPTIONAL', 'REQUIRED'];

/** The approvals request type every leave request runs through (backend `leave::APPROVAL_TYPE_CODE`). */
export const LEAVE_APPROVAL_TYPE_CODE = 'leave';

/**
 * The code the server shows instead of a private type (Iddah, newborn care, dialysis, a company private type) to a
 * reader outside the employee and the `leave.paper.open` circle; its `leave_type_id` is then the nil uuid (T-0178 R8,
 * T-0247, backend `leave::codes::PRIVATE`). Shown as «إجازة» / "Leave", never as a code.
 */
export const PRIVATE_LEAVE_CODE = 'private';
// T-0252 S4: the balance breakdown of an ACCRUAL balance and the pay tiers left of a sick one.
export type LeaveBalanceBreakdown = Schemas['LeaveBalanceBreakdown'];
export type LeaveTierLeft = Schemas['LeaveTierLeft'];
// T-0253: half-day leave, the first or the second half of one work day.
export type DayPart = Schemas['DayPart'];
export type HalfDay = Schemas['HalfDay'];
