import { addDays } from '@datropix/date-utils';
import { toLatinDigits } from '@/lib/digits';
import { isClock } from './logModel';
import type { Penalty, PenaltyKind, ViolationInput, ViolationSeverity, ViolationType, ViolationTypeInput } from './disciplineTypes';

/** Contract limits (T-0124 `ViolationTypeInput`, `ViolationInput`, `Penalty`). */
export const NAME_MAX = 300;
export const NOTES_MAX = 4000;
/** A deduction is 1–50000 bp of the daily wage (10000 = one day; at most 5 days — Labour Law Art. 70). */
export const BP_PER_DAY = 10_000;
export const MAX_DEDUCTION_BP = 50_000;
export const MAX_SUSPENSION_DAYS = 5;
/** A violation may be recorded up to a year back. */
export const RECORD_BACK_DAYS = 365;
export const CODE_PATTERN = /^[a-z][a-z0-9_]{1,59}$/;
/** A rule has 1 to 10 steps; the last one counts for every later time (T-0299). */
export const MAX_STEPS = 10;

export type Errors<K extends string> = Partial<Record<K, string>>;

/** How a penalty reads, as an i18n key of the `discipline` namespace and its values. */
export function penaltyText(penalty: Penalty): { key: string; values?: Record<string, string | number> } {
  switch (penalty.kind) {
    case 'DEDUCTION': {
      const bp = penalty.deduction_bp ?? 0;
      if (bp >= BP_PER_DAY) return { key: 'penalty.deductionDays', values: { days: trimNumber(bp / BP_PER_DAY) } };
      return { key: 'penalty.deductionPercent', values: { percent: trimNumber(bp / 100) } };
    }
    case 'SUSPENSION':
      return { key: 'penalty.suspension', values: { days: penalty.suspension_days ?? 0 } };
    default:
      return { key: `penalty.${penalty.kind}` };
  }
}

/** 1.5 → "1.5", 2 → "2", 0.333 → "0.33". */
function trimNumber(value: number): string {
  return String(Math.round(value * 100) / 100);
}

/** Whether a penalty takes money (a deduction or unpaid suspension days). */
export function takesMoney(kind: PenaltyKind): boolean {
  return kind === 'DEDUCTION' || kind === 'SUSPENSION';
}

/** Dismissal steps: the end of employment and its settlement stay a manual HR step. */
export function isDismissal(kind: PenaltyKind): boolean {
  return kind === 'DISMISSAL_WITH_AWARD' || kind === 'DISMISSAL_WITHOUT_AWARD';
}

// ---- the table: one type ---------------------------------------------------------------------

export interface StepValues {
  kind: PenaltyKind;
  /** DEDUCTION: % of the daily wage (100 = one day); SUSPENSION: days. Text as typed. */
  amount: string;
  /** As the law has it: what stands in `kind` and `amount` is then not sent. */
  law: boolean;
}

export interface TypeFormValues {
  code: string;
  category: string;
  name_ar: string;
  name_en: string;
  active: boolean;
  /** '' = none stated. */
  severity: ViolationSeverity | '';
  attachments_required: boolean;
  /** Nobody records or reports it without words. */
  reason_required: boolean;
  steps: StepValues[];
}

export const EMPTY_TYPE_FORM: TypeFormValues = {
  code: '',
  category: '',
  name_ar: '',
  name_en: '',
  active: true,
  severity: '',
  attachments_required: false,
  reason_required: true,
  steps: [{ kind: 'WRITTEN_WARNING', amount: '', law: false }],
};

/** The form of an existing type (deduction back as a percentage of the daily wage). */
export function typeFormOf(type: ViolationType): TypeFormValues {
  const steps = type.penalties.map((penalty, index) => {
    const amount =
      penalty.kind === 'DEDUCTION' ? trimNumber((penalty.deduction_bp ?? 0) / 100) : penalty.kind === 'SUSPENSION' ? String(penalty.suspension_days ?? '') : '';
    return { kind: penalty.kind, amount, law: type.step_sources?.[index] === 'LAW' && type.law_penalties?.[index] !== undefined };
  });
  return {
    code: type.code,
    category: type.category,
    name_ar: type.name_ar,
    name_en: type.name_en,
    active: type.active,
    severity: type.severity ?? '',
    attachments_required: type.attachments_required ?? false,
    reason_required: type.reason_required ?? false,
    steps,
  };
}

const number = (text: string): number | null => {
  const clean = toLatinDigits(text).replace(/[٫]/g, '.').trim();
  return /^\d+(\.\d{1,2})?$/.test(clean) ? Number(clean) : null;
};

/** One step → the contract `Penalty`, or the error key of its amount. */
export function stepPenalty(step: Pick<StepValues, 'kind' | 'amount'>): { penalty: Penalty | null; error?: string } {
  if (step.kind === 'DEDUCTION') {
    if (!step.amount.trim()) return { penalty: null, error: 'form.required' };
    const percent = number(step.amount);
    const bp = percent === null ? null : Math.round(percent * 100);
    if (bp === null || bp < 1 || bp > MAX_DEDUCTION_BP) return { penalty: null, error: 'table.error.deduction' };
    return { penalty: { kind: 'DEDUCTION', deduction_bp: bp, suspension_days: null } };
  }
  if (step.kind === 'SUSPENSION') {
    if (!step.amount.trim()) return { penalty: null, error: 'form.required' };
    const days = number(step.amount);
    if (days === null || !Number.isInteger(days) || days < 1 || days > MAX_SUSPENSION_DAYS) return { penalty: null, error: 'table.error.suspension' };
    return { penalty: { kind: 'SUSPENSION', deduction_bp: null, suspension_days: days } };
  }
  return { penalty: { kind: step.kind, deduction_bp: null, suspension_days: null } };
}

export type TypeFormErrors = Errors<'code' | 'category' | 'name_ar' | 'name_en' | 'severity' | `step${number}`>;

/** `law`: the penalties of the law of this rule, for the steps that follow it. */
export function validateType(values: TypeFormValues, { isNew, law = [] }: { isNew: boolean; law?: readonly Penalty[] }): { errors: TypeFormErrors; body: ViolationTypeInput | null } {
  const errors: TypeFormErrors = {};
  const code = values.code.trim();
  if (isNew) {
    if (!code) errors.code = 'form.required';
    else if (!CODE_PATTERN.test(code)) errors.code = 'table.error.code';
  }
  const category = values.category.trim();
  if (!category) errors.category = 'form.required';
  for (const key of ['name_ar', 'name_en'] as const) {
    const name = values[key].trim();
    if (!name) errors[key] = 'form.required';
    else if (name.length > NAME_MAX) errors[key] = 'form.tooLong';
  }
  const penalties: Penalty[] = [];
  values.steps.slice(0, MAX_STEPS).forEach((step, index) => {
    const asLaw = step.law ? law[index] : undefined;
    const { penalty, error } = asLaw ? { penalty: asLaw, error: undefined } : stepPenalty(step);
    if (penalty) penalties.push(penalty);
    else errors[`step${index}`] = error;
  });
  if (Object.keys(errors).length > 0) return { errors, body: null };
  return {
    errors,
    body: {
      code,
      category,
      name_ar: values.name_ar.trim(),
      name_en: values.name_en.trim(),
      active: values.active,
      penalties,
      attachments_required: values.attachments_required,
      reason_required: values.reason_required,
      // Null takes a stated one away again.
      severity: values.severity || null,
    },
  };
}

// ---- record a violation ----------------------------------------------------------------------

export interface ViolationFormValues {
  employee_id: string;
  violation_code: string;
  occurred_on: string;
  discovered_on: string;
  /** '' = not given. */
  occurred_time: string;
  /** '' = the one of the rule. */
  severity: ViolationSeverity | '';
  investigation_notes: string;
  /** He may read the notes and open the files. */
  share: boolean;
}

const isCivil = (value: string) => /^\d{4}-\d{2}-\d{2}$/.test(value);

/** The date part is valid enough to ask the server for a preview. */
export function canPreview(values: Pick<ViolationFormValues, 'employee_id' | 'violation_code' | 'occurred_on'>, today: string): boolean {
  return !!values.employee_id && !!values.violation_code && isCivil(values.occurred_on) && values.occurred_on <= today;
}

/** Labour Law Art. 69: no penalty for a violation discovered more than this many days ago (server: 422). */
export const DISCOVERY_WINDOW_DAYS = 30;

/** The earliest discovery date the server accepts today. */
export function earliestDiscovery(today: string): string {
  return addDays(today, -DISCOVERY_WINDOW_DAYS);
}

/** True when `discoveredOn` is past the Art. 69 window (the server's `today − discovered > 30`). */
export function discoveredTooLate(discoveredOn: string, today: string): boolean {
  return isCivil(discoveredOn) && discoveredOn < earliestDiscovery(today);
}

/** `reasonRequired`: the chosen rule is not recorded without words. */
export function validateViolation(values: ViolationFormValues, today: string, reasonRequired: boolean): { errors: Errors<keyof ViolationFormValues>; body: ViolationInput | null } {
  const errors: Errors<keyof ViolationFormValues> = {};
  if (!values.employee_id) errors.employee_id = 'form.required';
  if (!values.violation_code) errors.violation_code = 'form.required';
  if (!isCivil(values.occurred_on)) errors.occurred_on = 'form.required';
  else if (values.occurred_on > today) errors.occurred_on = 'record.error.future';
  else if (values.occurred_on < addDays(today, -RECORD_BACK_DAYS)) errors.occurred_on = 'record.error.tooOld';
  if (values.discovered_on) {
    if (!isCivil(values.discovered_on)) errors.discovered_on = 'form.invalid';
    else if (values.discovered_on > today) errors.discovered_on = 'record.error.future';
    else if (isCivil(values.occurred_on) && values.discovered_on < values.occurred_on) errors.discovered_on = 'record.error.beforeOccurred';
    else if (discoveredTooLate(values.discovered_on, today)) errors.discovered_on = 'record.error.discoveredTooLate';
  }
  if (values.occurred_time && !isClock(values.occurred_time)) errors.occurred_time = 'record.error.time';
  const notes = values.investigation_notes.trim();
  if (!notes && reasonRequired) errors.investigation_notes = 'form.required';
  else if (notes.length > NOTES_MAX) errors.investigation_notes = 'form.tooLong';
  if (Object.keys(errors).length > 0) return { errors, body: null };
  return {
    errors,
    body: {
      employee_id: values.employee_id,
      violation_code: values.violation_code,
      occurred_on: values.occurred_on,
      discovered_on: values.discovered_on || null,
      ...(notes ? { investigation_notes: notes } : {}),
      ...(values.occurred_time ? { occurred_time: values.occurred_time } : {}),
      ...(values.severity ? { severity: values.severity } : {}),
      share_with_employee: values.share,
    },
  };
}

/** A server problem → the message key of the record form. */
export const SERVER_CODE: Record<string, string> = {
  IN_THE_FUTURE: 'record.error.future',
  TOO_FAR_BACK: 'record.error.tooOld',
  BEFORE_HIRE_DATE: 'record.error.beforeHire',
  BEFORE_OCCURRED_ON: 'record.error.beforeOccurred',
  DISCOVERED_OVER_30_DAYS_AGO: 'record.error.discoveredTooLate',
  INACTIVE: 'record.error.inactive',
  NOT_FOR_EMPLOYEE: 'record.error.notForEmployee',
  OWN_VIOLATION_RECORD: 'record.error.ownRecord',
  UNKNOWN: 'form.invalid',
  TOO_LONG: 'form.tooLong',
  INVALID_LENGTH: 'form.tooLong',
  REQUIRED: 'form.required',
  DUPLICATE: 'table.error.duplicate',
  DEDUCTION_BP_OUT_OF_RANGE: 'table.error.deduction',
  SUSPENSION_DAYS_OUT_OF_RANGE: 'table.error.suspension',
};
