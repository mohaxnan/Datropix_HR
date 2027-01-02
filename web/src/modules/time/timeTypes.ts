import type { Schemas } from '@datropix/api-client';

/** Time & attendance shapes — the T-0120 contract (`contracts/openapi.yaml`, generated client). */
export type Shift = Schemas['Shift'];
export type ShiftInput = Schemas['ShiftInput'];
export type ShiftDetails = Schemas['ShiftDetails'];
export type ShiftAssignment = Schemas['ShiftAssignment'];
export type ShiftAssignmentInput = Schemas['ShiftAssignmentInput'];
export type PunchRecord = Schemas['PunchRecord'];
export type PunchInput = Schemas['PunchInput'];
/** A punch outside every punch window (T-0255): kept, and counted only after HR accepts it for a day. */
export type OutsidePunch = Schemas['OutsidePunch'];
export type OutsidePunchReason = Schemas['OutsidePunchReason'];
export type OutsidePunchState = Schemas['OutsidePunchState'];
export type PunchDirection = Schemas['PunchDirection'];
export type PunchImportResult = Schemas['PunchImportResult'];
export type AttendanceDay = Schemas['AttendanceDay'];
export type DayStatus = Schemas['DayStatus'];
export type AttendanceTotals = Schemas['AttendanceTotals'];
export type EmployeeAttendance = Schemas['EmployeeAttendance'];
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

// Short absences (T-0207 contract): hours away inside one work day.
export type ShortAbsence = Schemas['ShortAbsence'];
export type ShortAbsenceInput = Schemas['ShortAbsenceInput'];
export type ShortAbsencePeriod = Schemas['ShortAbsencePeriod'];
export type ShortAbsencePreview = Schemas['ShortAbsencePreview'];
export type ShortAbsenceProblem = Schemas['ShortAbsenceProblem'];
export type ShortAbsenceStatus = Schemas['ShortAbsenceStatus'];
// The employee's excuse policy on a short absence (T-0237 slice 2).
export type ExcuseReasonKind = Schemas['ExcuseReasonKind'];
export type ExcusePolicyProblem = Schemas['ExcusePolicyProblem'];
export type ExcuseRemaining = Schemas['ExcuseRemaining'];
export type ShortAbsenceExcusePolicy = Schemas['ShortAbsenceExcusePolicy'];
export type ShortAbsenceDayEffect = Schemas['ShortAbsenceDayEffect'];
export type ShortAbsenceDayFigures = Schemas['ShortAbsenceDayFigures'];

/** The approvals request type of short absences (backend `attendance::short_absence::APPROVAL_TYPE_CODE`). */
export const SHORT_ABSENCE_TYPE_CODE = 'short_absence';

// Overtime requests (T-0207 slice 2): overtime of one day, asked before or after it is worked.
export type OvertimeRequest = Schemas['OvertimeRequest'];
export type OvertimeRequestInput = Schemas['OvertimeRequestInput'];
export type OvertimeRequestPreview = Schemas['OvertimeRequestPreview'];
export type OvertimeRequestProblem = Schemas['OvertimeRequestProblem'];
export type OvertimeRequestStatus = Schemas['OvertimeRequestStatus'];
export type OvertimeRequestEffect = Schemas['OvertimeRequestEffect'];

/** The approvals request type of overtime requests (backend `attendance::overtime_request`). */
export const OVERTIME_REQUEST_TYPE_CODE = 'overtime_request';
