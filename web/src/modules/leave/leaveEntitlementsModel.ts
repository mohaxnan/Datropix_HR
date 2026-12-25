import { isCivilDate } from '@datropix/date-utils';
import type { ApiFailure } from '@/lib/apiResult';
import { type Errors, optionalInt } from './leaveModel';
import type { EntitlementTerms, LeaveAudience, LeaveEntitlement, LeaveEntitlementChange, LeaveEntitlementInput } from './leaveTypes';
import { type AudienceValues, ALL_EMPLOYEES, audienceKind, audienceValuesOf } from './leaveTypesModel';

/**
 * The rules of the annual entitlement screens (T-0252 S1): the company list form, the law's floor (Art. 109: 21 days a
 * year, 30 from five years of service on; mirror of backend `law::annual_floor` and `entitlements::validate`), the
 * employee's service on a date, and the sentence for every refusal the server may send.
 */

/** Art. 109: never fewer days a year than these. */
export const LAW_DAYS = 21;
export const LAW_DAYS_AFTER = 30;
export const LAW_AFTER_YEARS = 5;
/** Backend `MAX_DAYS_PER_YEAR` and `MAX_UPGRADE_AFTER_YEARS`. */
export const MAX_DAYS = 366;
export const MAX_AFTER_YEARS = 50;

const REQUIRED = 'leave:form.required';

export interface EntitlementValues {
  name_ar: string;
  name_en: string;
  days_per_year: string;
  has_upgrade: boolean;
  after_years: string;
  upgrade_days: string;
  audience: AudienceValues;
  is_default: boolean;
  active: boolean;
}

export type EntitlementField = 'name_ar' | 'name_en' | 'days_per_year' | 'after_years' | 'upgrade_days' | 'is_default' | 'audience';

/** A new entitlement starts at the law: 21 days, 30 after five years, for every holder. */
export function emptyEntitlement(first: boolean): EntitlementValues {
  return {
    name_ar: '',
    name_en: '',
    days_per_year: String(LAW_DAYS),
    has_upgrade: true,
    after_years: String(LAW_AFTER_YEARS),
    upgrade_days: String(LAW_DAYS_AFTER),
    audience: ALL_EMPLOYEES,
    // The first one of the company is its default: a recalculation then has something to give.
    is_default: first,
    active: true,
  };
}

export function entitlementValuesOf(entitlement: LeaveEntitlement): EntitlementValues {
  return {
    name_ar: entitlement.name_ar,
    name_en: entitlement.name_en,
    days_per_year: String(entitlement.days_per_year),
    has_upgrade: !!entitlement.upgrade,
    after_years: String(entitlement.upgrade?.after_years ?? LAW_AFTER_YEARS),
    upgrade_days: String(entitlement.upgrade?.days_per_year ?? LAW_DAYS_AFTER),
    audience: audienceValuesOf(entitlement.upgrade?.audience),
    is_default: entitlement.is_default,
    active: entitlement.active,
  };
}

const whole = (text: string): number | null => {
  const value = optionalInt(text);
  return value === null || Number.isNaN(value) ? null : value;
};

/**
 * Every problem of the form at once, as the server checks it. The law's floor is said with its value
 * (`leave:ent.law.*`): a number below 21, or below 30 for an upgrade from five years on, is never accepted.
 */
export function validateEntitlement(values: EntitlementValues): Errors<EntitlementField> {
  const errors: Errors<EntitlementField> = {};
  for (const field of ['name_ar', 'name_en'] as const) {
    const length = values[field].trim().length;
    if (length === 0) errors[field] = REQUIRED;
    else if (length > 100) errors[field] = 'leave:ent.nameTooLong';
  }
  const days = whole(values.days_per_year);
  if (values.days_per_year.trim() === '') errors.days_per_year = REQUIRED;
  else if (days === null) errors.days_per_year = 'leave:types.wholeNumber';
  else if (days < LAW_DAYS) errors.days_per_year = 'leave:ent.law.days';
  else if (days > MAX_DAYS) errors.days_per_year = 'leave:ent.daysMax';
  if (values.has_upgrade) {
    const after = whole(values.after_years);
    const upgrade = whole(values.upgrade_days);
    if (values.after_years.trim() === '') errors.after_years = REQUIRED;
    else if (after === null || after < 1 || after > MAX_AFTER_YEARS) errors.after_years = 'leave:ent.afterRange';
    if (values.upgrade_days.trim() === '') errors.upgrade_days = REQUIRED;
    else if (upgrade === null) errors.upgrade_days = 'leave:types.wholeNumber';
    else if (upgrade > MAX_DAYS) errors.upgrade_days = 'leave:ent.daysMax';
    else if (after !== null && after >= LAW_AFTER_YEARS && upgrade < LAW_DAYS_AFTER) errors.upgrade_days = 'leave:ent.law.upgrade';
    else if (days !== null && upgrade <= days) errors.upgrade_days = 'leave:ent.upgradeNotMore';
  }
  if (values.is_default && !values.active) errors.is_default = 'leave:ent.defaultInactive';
  return errors;
}

/** Without a single upgrade rule, the law alone raises the entitlement at five years: said under the form. */
export function lawRaisesAtFive(values: EntitlementValues): boolean {
  const days = whole(values.days_per_year);
  if (days === null || days >= LAW_DAYS_AFTER) return false;
  if (!values.has_upgrade) return true;
  const after = whole(values.after_years);
  const upgrade = whole(values.upgrade_days);
  // An upgrade before five years that stays below the law's 30 (u659-1): at five the law still raises it.
  const earlyBelowLaw = after !== null && after < LAW_AFTER_YEARS && (upgrade === null || upgrade < LAW_DAYS_AFTER);
  return after === null || after > LAW_AFTER_YEARS || earlyBelowLaw || values.audience.mode === 'rules';
}

/** The contract body. `audience` is the checked one (null = every holder). */
export function toEntitlementInput(values: EntitlementValues, audience: LeaveAudience | null): LeaveEntitlementInput {
  return {
    name_ar: values.name_ar.trim(),
    name_en: values.name_en.trim(),
    days_per_year: whole(values.days_per_year) ?? LAW_DAYS,
    upgrade: values.has_upgrade
      ? { after_years: whole(values.after_years) ?? LAW_AFTER_YEARS, days_per_year: whole(values.upgrade_days) ?? LAW_DAYS_AFTER, audience }
      : null,
    is_default: values.is_default,
    active: values.active,
  };
}

/** The server's field refusals of the form (`upgrade.audience.*` are shown by the audience picker). */
export function entitlementServerErrors(details: ApiFailure['details']): Errors<EntitlementField> {
  const errors: Errors<EntitlementField> = {};
  for (const { field, code } of details) {
    if (field === 'name_ar' || field === 'name_en') errors[field] = 'leave:form.invalid';
    else if (field === 'days_per_year') errors.days_per_year = code === 'BELOW_STATUTORY_MINIMUM' ? 'leave:ent.law.days' : 'leave:ent.daysMax';
    else if (field === 'upgrade.after_years') errors.after_years = 'leave:ent.afterRange';
    else if (field === 'upgrade.days_per_year') {
      errors.upgrade_days =
        code === 'BELOW_STATUTORY_MINIMUM' ? 'leave:ent.law.upgrade' : code === 'NOT_MORE_THAN_DAYS_PER_YEAR' ? 'leave:ent.upgradeNotMore' : 'leave:ent.daysMax';
    } else if (field === 'is_default') errors.is_default = 'leave:ent.defaultInactive';
    else if (field.startsWith('upgrade.audience')) errors.audience = 'leave:ent.audienceInvalid';
  }
  return errors;
}

// --- reading the terms ------------------------------------------------------------------------------

/** How the list and the history say an upgrade: who gets it, never names (ids only on the server). */
export function upgradeAudienceKind(entitlement: LeaveEntitlement): 'ALL' | 'RULES' {
  return audienceKind(entitlement.upgrade?.audience) === 'RULES' ? 'RULES' : 'ALL';
}

/** The terms in words: an i18n key of `leave:` and its values (`count` = the years, for the Arabic plural forms). */
export function termsText(terms: Pick<EntitlementTerms, 'days_per_year' | 'upgrade_after_years' | 'upgrade_days'>): {
  key: string;
  values: Record<string, number>;
} {
  return terms.upgrade_after_years !== null && terms.upgrade_days !== null
    ? { key: 'ent.termsUpgrade', values: { days: terms.days_per_year, upgradeDays: terms.upgrade_days, count: terms.upgrade_after_years } }
    : { key: 'ent.terms', values: { days: terms.days_per_year } };
}

/** The law's numbers that refusal sentences name (u659-10): changed here only. */
export const LAW_VALUES = { days: LAW_DAYS, after: LAW_DAYS_AFTER, years: LAW_AFTER_YEARS } as const;

// --- service on a date ------------------------------------------------------------------------------

/** Whole years of service on `on` from `hireDate` (an anniversary counts on its day). */
export function serviceYears(hireDate: string, on: string): number {
  if (!isCivilDate(hireDate) || !isCivilDate(on) || on < hireDate) return 0;
  const years = Number(on.slice(0, 4)) - Number(hireDate.slice(0, 4));
  return on.slice(5) < hireDate.slice(5) ? years - 1 : years;
}

/**
 * True when assigning `entitlement` from `from` would surely give fewer days than the law for this service: such an
 * entitlement is not offered. An upgrade limited to some holders is left to the server (it alone knows the groups).
 */
export function surelyBelowLaw(entitlement: LeaveEntitlement, hireDate: string, from: string): boolean {
  const years = serviceYears(hireDate, from);
  if (years < LAW_AFTER_YEARS) return entitlement.days_per_year < LAW_DAYS;
  const upgrade = entitlement.upgrade;
  if (upgrade && years >= upgrade.after_years) {
    if (upgradeAudienceKind(entitlement) === 'RULES') return Math.max(entitlement.days_per_year, upgrade.days_per_year) < LAW_DAYS_AFTER;
    return upgrade.days_per_year < LAW_DAYS_AFTER;
  }
  return entitlement.days_per_year < LAW_DAYS_AFTER;
}

// --- the assign form --------------------------------------------------------------------------------

export interface AssignValues {
  entitlement_id: string;
  effective_from: string;
}

export function validateAssign(values: AssignValues, bounds: { hireDate: string; endDate: string | null }): Errors<keyof AssignValues> {
  const errors: Errors<keyof AssignValues> = {};
  if (!values.entitlement_id) errors.entitlement_id = REQUIRED;
  if (!values.effective_from) errors.effective_from = REQUIRED;
  else if (!isCivilDate(values.effective_from)) errors.effective_from = 'leave:form.dateInvalid';
  else if (values.effective_from < bounds.hireDate) errors.effective_from = 'leave:error.BEFORE_HIRE_DATE';
  else if (bounds.endDate && values.effective_from > bounds.endDate) errors.effective_from = 'leave:error.AFTER_EMPLOYMENT_END';
  return errors;
}

// --- the recalculation -------------------------------------------------------------------------------

/** q651-4: the change lowers what he has available on the compared day (still within the law): it is marked. */
export function lowersBalance(change: LeaveEntitlementChange): boolean {
  return change.available_after_x100 < change.available_before_x100;
}

/** Fewer days a year after than before (a switched-off entitlement moves its holders to the default). */
export function lowersRate(change: LeaveEntitlementChange): boolean {
  return change.before !== null && change.after.days_per_year < change.before.days_per_year;
}

// --- refusals ----------------------------------------------------------------------------------------

/**
 * The codes a refusal may carry, each with its own sentence under `leave:ent.refusal.<CODE>`. The server work of
 * q651-2 (past dates over a locked pay run, ended employees) and q651-6 (one's own entitlement) adds codes; the close
 * names are folded into one sentence each so that a renamed code still reads right. #658 named them: `employee_id`
 * OWN_ENTITLEMENT (SELF), `effective_from` PAYROLL_LOCKED / PAYROLL_BUSY, `employee_id` EMPLOYEE_INACTIVE (no longer
 * active: his settlement counted the balance) and the recalculation refusal KEEPS_HIGHER_RATE, each with its own sentence.
 */
const SELF_CODES = ['OWN_ENTITLEMENT', 'OWN_RECORD', 'OWN_EMPLOYEE', 'OWN_LEAVE', 'SELF_ASSIGNMENT', 'SELF_NOT_ALLOWED', 'SELF'];
const LOCKED_CODES = ['PAYROLL_LOCKED', 'BEFORE_LOCKED_PAY_RUN', 'BEFORE_PAYROLL_LOCK', 'PAY_RUN_LOCKED', 'LOCKED_PERIOD'];
const ENDED_CODES = ['AFTER_EMPLOYMENT_END', 'EMPLOYMENT_ENDED', 'EMPLOYEE_ENDED', 'ENDED'];
const OWN_SENTENCE = new Set([
  'BELOW_STATUTORY_MINIMUM',
  'BEFORE_HIRE_DATE',
  'NOT_FOUND',
  'INACTIVE',
  'OUT_OF_RANGE',
  'NOT_MORE_THAN_DAYS_PER_YEAR',
  'INVALID_VALUE',
  'NO_ANNUAL_TYPE',
  'PAYROLL_BUSY',
  'EMPLOYEE_INACTIVE',
  'KEEPS_HIGHER_RATE',
]);

/** One refusal code → the key of its sentence (`leave:`), or null when only the general message fits. */
export function refusalKey(code: string, field = ''): string | null {
  if (SELF_CODES.includes(code)) return 'ent.refusal.SELF';
  if (LOCKED_CODES.includes(code)) return 'ent.refusal.PAYROLL_LOCKED';
  if (ENDED_CODES.includes(code)) return 'ent.refusal.ENDED';
  // `INACTIVE` on the employee is the ended employee; on the entitlement it is a switched-off entitlement.
  if (code === 'INACTIVE' && field.startsWith('employee')) return 'ent.refusal.ENDED';
  if (code === 'NOT_FOUND' && field.startsWith('employee')) return 'ent.refusal.EMPLOYEE_NOT_FOUND';
  return OWN_SENTENCE.has(code) ? `ent.refusal.${code}` : null;
}

/**
 * The sentence for a failed assign / recalculation: the first field refusal we can say, else the failure's own code.
 * null = the general save message (session ended, not allowed, network…) says it.
 */
export function failureRefusalKey(failure: ApiFailure): string | null {
  for (const detail of failure.details) {
    const key = refusalKey(detail.code, detail.field);
    if (key) return key;
  }
  return refusalKey(failure.code);
}
