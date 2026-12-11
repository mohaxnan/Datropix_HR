import type { Schemas } from '@datropix/api-client';

/** Time & attendance shapes — the T-0120 contract (`contracts/openapi.yaml`, generated client). */
export type Shift = Schemas['Shift'];
export type ShiftInput = Schemas['ShiftInput'];
export type ShiftDetails = Schemas['ShiftDetails'];
export type ShiftAssignment = Schemas['ShiftAssignment'];
export type ShiftAssignmentInput = Schemas['ShiftAssignmentInput'];
export type PunchRecord = Schemas['PunchRecord'];
export type PunchInput = Schemas['PunchInput'];
export type PunchDirection = Schemas['PunchDirection'];
export type PunchImportResult = Schemas['PunchImportResult'];
export type AttendanceDay = Schemas['AttendanceDay'];
export type DayStatus = Schemas['DayStatus'];
export type AttendanceTotals = Schemas['AttendanceTotals'];
export type EmployeeAttendance = Schemas['EmployeeAttendance'];
export type AttendanceSummary = Schemas['AttendanceSummary'];
export type AttendanceSummaryItem = Schemas['AttendanceSummaryItem'];
export type AttendanceCorrection = Schemas['AttendanceCorrection'];
export type CorrectionInput = Schemas['CorrectionInput'];
export type CorrectionStatus = Schemas['CorrectionStatus'];

export const DAY_STATUSES: readonly DayStatus[] = [
  'PRESENT',
  'ABSENT',
  'ON_LEAVE',
  'WEEKEND',
  'HOLIDAY',
  'NOT_SCHEDULED',
  'NOT_EMPLOYED',
];
export const CORRECTION_STATUSES: readonly CorrectionStatus[] = ['PENDING', 'APPROVED', 'REJECTED', 'CANCELLED'];

/** The approvals request type every attendance correction runs through (backend `attendance::APPROVAL_TYPE_CODE`). */
export const CORRECTION_APPROVAL_TYPE_CODE = 'attendance_correction';
