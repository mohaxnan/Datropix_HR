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
export type SheetOpinionCode = Schemas['SheetOpinionCode'];
export type SheetOpinion = Schemas['SheetOpinion'];
export type SheetOpinionInput = Schemas['SheetOpinionInput'];

/** Which sheet: the same key as a payroll run. */
export interface SheetKey {
  readonly entity: string;
  /** `YYYY-MM`. */
  readonly month: string;
}
