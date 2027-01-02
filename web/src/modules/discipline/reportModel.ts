import { addDays, instantToCivilDate } from '@datropix/date-utils';
import { type ApiFailure } from '@/lib/apiResult';
import { NOTES_MAX, SERVER_CODE } from './disciplineModel';
import type { ViolationReport, ViolationReportInput, ViolationReportStatus, ViolationReportUpdate, ViolationSeverity } from './disciplineTypes';
import { isClock } from './logModel';

// A manager's report of a violation (T-0299): it waits for approval and becomes a violation only then.

export const REPORT_STATUSES: readonly ViolationReportStatus[] = ['PENDING', 'APPROVED', 'REJECTED', 'CANCELLED'];

/** A violation is not reported when more than this many days have passed (Labour Law Art. 69). */
export const REPORT_WINDOW_DAYS = 30;
export const earliestReport = (today: string): string => addDays(today, -REPORT_WINDOW_DAYS);

/** What the form holds; employee, violation and severity cannot be changed after sending. */
export interface ReportFormValues {
  employee_id: string;
  violation_code: string;
  occurred_on: string;
  occurred_time: string;
  severity: ViolationSeverity | '';
  description: string;
}

export type ReportErrors = Partial<Record<keyof ReportFormValues, string>>;

function checkFacts(values: Pick<ReportFormValues, 'occurred_on' | 'occurred_time' | 'description'>, today: string, reasonRequired: boolean): { errors: ReportErrors; body: ViolationReportUpdate } {
  const errors: ReportErrors = {};
  const description = values.description.trim();
  if (!values.occurred_on) errors.occurred_on = 'form.required';
  else if (values.occurred_on > today) errors.occurred_on = 'record.error.future';
  else if (values.occurred_on < earliestReport(today)) errors.occurred_on = 'report.error.tooOld';
  if (values.occurred_time && !isClock(values.occurred_time)) errors.occurred_time = 'record.error.time';
  if (!description && reasonRequired) errors.description = 'form.required';
  else if (description.length > NOTES_MAX) errors.description = 'form.tooLong';
  return { errors, body: { occurred_on: values.occurred_on, occurred_time: values.occurred_time || null, description: description || null } };
}

/** `reasonRequired`: the chosen rule is not reported without words. */
export function validateReport(values: ReportFormValues, today: string, reasonRequired: boolean): { errors: ReportErrors; body: ViolationReportInput | null } {
  const { errors, body } = checkFacts(values, today, reasonRequired);
  if (!values.employee_id) errors.employee_id = 'form.required';
  if (!values.violation_code) errors.violation_code = 'form.required';
  if (Object.keys(errors).length > 0) return { errors, body: null };
  return {
    errors,
    body: { employee_id: values.employee_id, violation_code: values.violation_code, ...body, ...(values.severity ? { severity: values.severity } : {}) },
  };
}

/** The 30 days of a report count from the day it was sent, also when it is corrected later. */
export const sentOn = (report: Pick<ViolationReport, 'created_at'>): string => instantToCivilDate(report.created_at);

/** The words for a date that is refused count from today in a new report, from its own day in one that is corrected. */
const OF_CORRECTION: Record<string, string> = { 'record.error.future': 'report.error.afterSent', 'report.error.tooOld': 'report.error.tooOldWhenSent' };
const asCorrection = (errors: ReportErrors): ReportErrors =>
  errors.occurred_on ? { ...errors, occurred_on: OF_CORRECTION[errors.occurred_on] ?? errors.occurred_on } : errors;

export function validateReportUpdate(values: Pick<ReportFormValues, 'occurred_on' | 'occurred_time' | 'description'>, reportedOn: string, reasonRequired: boolean) {
  const { errors: found, body } = checkFacts(values, reportedOn, reasonRequired);
  const errors = asCorrection(found);
  return { errors, body: Object.keys(errors).length > 0 ? null : body };
}

const FIELDS: readonly (keyof ReportFormValues)[] = ['employee_id', 'violation_code', 'occurred_on', 'occurred_time', 'severity', 'description'];

/** The server's answer on the fields of the form. */
export function reportRefusal(failure: ApiFailure): ReportErrors {
  const errors: ReportErrors = {};
  for (const { field, code } of failure.details) {
    const known = FIELDS.find((name) => name === field);
    if (!known) continue;
    if (known === 'occurred_on' && /TOO_FAR_BACK|OVER_30_DAYS/.test(code)) errors[known] = 'report.error.tooOld';
    else if (known === 'violation_code' && code === 'INACTIVE') errors[known] = 'record.error.typeInactive';
    else if (known === 'severity' && code === 'INACTIVE') errors[known] = 'severities.inactive';
    else if (code === 'OWN_VIOLATION_RECORD') errors[known] = 'report.error.own';
    else errors[known] = SERVER_CODE[code] ?? 'form.invalid';
  }
  return errors;
}

/** The same for a report that is corrected. */
export const correctionRefusal = (failure: ApiFailure): ReportErrors => asCorrection(reportRefusal(failure));

/** PENDING is also the state of a report returned to who sent it: only `can_edit` tells him so. */
export const reportState = (report: Pick<ViolationReport, 'status' | 'can_edit'>): ViolationReportStatus | 'RETURNED' => (report.can_edit ? 'RETURNED' : report.status);
