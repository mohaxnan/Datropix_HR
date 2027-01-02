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

/** Which sheet: of a legal entity, or of one of its pay groups that counts other days than the month (T-0288). */
export interface SheetKey {
  readonly entity: string;
  /** `YYYY-MM`. */
  readonly month: string;
  /** Null = the sheet of the legal entity. */
  readonly group: string | null;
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

// --- T-0256: the daily issues board and "ready for payroll" ---
export type SheetBoard = Schemas['SheetBoard'];
export type SheetBoardIssue = Schemas['SheetBoardIssue'];
export type SheetBoardKind = Schemas['SheetBoardKind'];
export type SheetBoardState = Schemas['SheetBoardState'];
export type SheetBoardAction = Schemas['SheetBoardAction'];
export type SheetBoardCount = Schemas['SheetBoardCount'];
export type SheetBoardRowInput = Schemas['SheetBoardRowInput'];
export type SheetBoardActionInput = Schemas['SheetBoardActionInput'];
export type SheetBoardActionResult = Schemas['SheetBoardActionResult'];
export type SheetBoardRowResult = Schemas['SheetBoardRowResult'];
export type SheetBoardRefusalCode = Schemas['SheetBoardRefusalCode'];
export type SheetReadyDays = Schemas['SheetReadyDays'];
export type SheetReadyDay = Schemas['SheetReadyDay'];
export type SheetReadyChange = Schemas['SheetReadyChange'];
