import type { Schemas } from '@datropix/api-client';

/** The monthly attendance sheet — the T-0149 contract (`contracts/openapi.yaml`, generated client). */
export type TimeSheet = Schemas['TimeSheet'];
export type SheetCounts = Schemas['SheetCounts'];
export type SheetPolicy = Schemas['SheetPolicy'];
export type SheetEmployee = Schemas['SheetEmployee'];
export type SheetEmployeeState = Schemas['SheetEmployeeState'];
export type SheetTotals = Schemas['SheetTotals'];
export type SheetItem = Schemas['SheetItem'];
export type SheetItemType = Schemas['SheetItemType'];
export type SheetItemState = Schemas['SheetItemState'];
export type SheetItemGroup = Schemas['SheetItemGroup'];
export type SheetDecisionCode = Schemas['SheetDecisionCode'];
export type SheetDecisionInput = Schemas['SheetDecisionInput'];
export type SheetDecisionResult = Schemas['SheetDecisionResult'];
export type SheetRefusalCode = Schemas['SheetRefusalCode'];
export type SheetShortAbsence = Schemas['SheetShortAbsence'];
export type SheetOpinionCode = Schemas['SheetOpinionCode'];
export type SheetOpinion = Schemas['SheetOpinion'];
export type SheetOpinionInput = Schemas['SheetOpinionInput'];

/** Which sheet: the same key as a payroll run. */
export interface SheetKey {
  readonly entity: string;
  /** `YYYY-MM`. */
  readonly month: string;
}

// --- part 2b: confirming, the history, differences, the employee's own month ---
export type TimeSheetListItem = Schemas['TimeSheetListItem'];
export type SheetStatus = Schemas['SheetStatus'];
export type SheetPayRunState = Schemas['SheetPayRunState'];
export type SheetConfirmInput = Schemas['SheetConfirmInput'];
export type SheetEvent = Schemas['SheetEvent'];
export type SheetDayValue = Schemas['SheetDayValue'];
export type SheetDifference = Schemas['SheetDifference'];
export type SheetDifferenceStatus = Schemas['SheetDifferenceStatus'];
export type SheetDifferenceAction = Schemas['SheetDifferenceAction'];
export type SheetDifferenceInput = Schemas['SheetDifferenceInput'];
export type MyAttendanceMonth = Schemas['MyAttendanceMonth'];
export type MyAttendanceMonthItem = Schemas['MyAttendanceMonthItem'];
