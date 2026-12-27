import { isCivilDate } from '@datropix/date-utils';
import { toLatinDigits } from '@/lib/digits';
import { type Errors, type TypeVersionValues, optionalInt, payPercent } from './leaveModel';
import type { DayCount, EventRule, LeaveAudience, LeaveType, LeaveTypeCreateInput, LeaveTypeFloor } from './leaveTypes';
import { COMPANY_RULE, type WindowRule, windowRuleError, windowRuleValue } from './requestWindowModel';

/** The rules of the leave types settings page (T-0248 S3): the two lists, the law's minimum, the company's own type. */

const REQUIRED = 'leave:form.required';

// --- the two lists -------------------------------------------------------------------------------

/** "نظام العمل" first, then the company's own types; a type without `origin` (older answer) counts as statutory. */
export function groupTypes(types: readonly LeaveType[]): { statutory: LeaveType[]; company: LeaveType[] } {
  return {
    statutory: types.filter((type) => type.origin !== 'COMPANY'),
    company: types.filter((type) => type.origin === 'COMPANY'),
  };
}

/**
 * Who may ask, as the list says it: never names or ids (the list is read by more people than HR). `hidden` = the
 * server withheld the audience from this reader (`audience_hidden`, s631-2): "restricted", never "every employee".
 */
export function audienceKind(audience: LeaveAudience | null | undefined, hidden = false): 'ALL' | 'RULES' | 'HIDDEN' {
  if (hidden) return 'HIDDEN';
  if (!audience) return 'ALL';
  const lists = [audience.legal_entity_ids, audience.org_unit_ids, audience.role_codes, audience.group_ids, audience.include, audience.exclude];
  return lists.some((list) => (list?.length ?? 0) > 0) || !!audience.min_service_months ? 'RULES' : 'ALL';
}

// --- the law's minimum (mirror of backend `law::below_floor`) ------------------------------------------

/** A field of the version form that the law's minimum can refuse. */
export type FloorField =
  | 'enabled'
  | 'day_count'
  | 'annual_days'
  | 'annual_days_after'
  | 'threshold_years'
  | 'pay_percent'
  | 'min_days'
  | 'max_days'
  | 'once_per_employment'
  | 'min_service_days'
  | 'gender'
  | 'paper'
  | 'private'
  | 'event_rule'
  | 'self_service'
  | 'max_days_per_year';

/** `None` = no limit: the company's limit is at least the law's (none when the law has none). */
function atLeast(own: number | null, law: number | null): boolean {
  if (own === null) return true;
  if (law === null) return false;
  return own >= law;
}

const whole = (text: string): number | null => {
  const value = optionalInt(text);
  return value === null || Number.isNaN(value) ? null : value;
};

function paperAfter(values: TypeVersionValues): number | null {
  if (values.paper_rule === 'NEVER') return null;
  if (values.paper_rule === 'ALWAYS') return 0;
  return whole(values.paper_days);
}

/** The fields where a statutory version gives less than the law, in form order (empty = within the law). */
export function belowFloor(values: TypeVersionValues, floor: LeaveTypeFloor): FloorField[] {
  const fields: FloorField[] = [];
  if (!values.enabled) fields.push('enabled');
  if (floor.day_count === 'WORKING' && values.day_count === 'CALENDAR') fields.push('day_count');
  const own = [whole(values.annual_days), whole(values.annual_days_after), whole(values.threshold_years)] as const;
  if (floor.annual_days !== null && floor.annual_days_after !== null && floor.threshold_years !== null && own.every((n) => n !== null)) {
    if (own[0]! < floor.annual_days) fields.push('annual_days');
    if (own[1]! < floor.annual_days_after) fields.push('annual_days_after');
    if (own[2]! > floor.threshold_years) fields.push('threshold_years');
  }
  const pay = Number(toLatinDigits(values.pay_percent.trim()));
  if (values.balance_rule !== 'SICK_TIERS' && values.pay_percent.trim() && Number.isFinite(pay) && Math.round(pay * 100) < floor.pay_bp) {
    fields.push('pay_percent');
  }
  if ((whole(values.min_days) ?? 1) > (floor.min_days ?? 1)) fields.push('min_days');
  if (!atLeast(whole(values.max_days), floor.max_days)) fields.push('max_days');
  // "Once per employment" is not in the floor (the contract does not send the law's value): only the server refuses it.
  const service = whole(values.min_service_days);
  if (service !== null && service > floor.min_service_days) fields.push('min_service_days');
  if (values.gender && values.gender !== floor.gender) fields.push('gender');
  if (!atLeast(paperAfter(values), floor.paper_after_days)) fields.push('paper');
  if (floor.private && !values.private) fields.push('private');
  if (floor.event_rule === 'REQUIRED' && values.event_rule !== 'REQUIRED') fields.push('event_rule');
  if (!floor.self_service && values.self_service) fields.push('self_service');
  if (whole(values.max_days_per_year) !== null && !floor.max_days_per_year_allowed) fields.push('max_days_per_year');
  return fields;
}

const SERVER_FIELDS: Readonly<Record<string, FloorField>> = {
  enabled: 'enabled',
  day_count: 'day_count',
  annual_days: 'annual_days',
  annual_days_after: 'annual_days_after',
  threshold_years: 'threshold_years',
  pay_bp: 'pay_percent',
  min_days: 'min_days',
  max_days: 'max_days',
  once_per_employment: 'once_per_employment',
  min_service_days: 'min_service_days',
  gender: 'gender',
  paper_after_days: 'paper',
  private: 'private',
  event_rule: 'event_rule',
  self_service: 'self_service',
  max_days_per_year: 'max_days_per_year',
};

/** The server's `BELOW_STATUTORY_MINIMUM` refusals: the fields the form shows them under, and whether one has no field here. */
export function serverBelowFloor(details: ReadonlyArray<{ field: string; code: string }>): { fields: FloorField[]; other: boolean } {
  const fields: FloorField[] = [];
  let other = false;
  for (const { field, code } of details) {
    if (code !== 'BELOW_STATUTORY_MINIMUM') continue;
    const known = SERVER_FIELDS[field];
    if (known) fields.push(known);
    else other = true;
  }
  return { fields, other };
}

/** The sentence under a refused field, with the law's value: an i18n key (`leave:`) and its values. */
export function floorMessage(field: FloorField, floor: LeaveTypeFloor): { key: string; values?: Record<string, number> } {
  switch (field) {
    case 'annual_days':
      return { key: 'types.floor.annual_days', values: { n: floor.annual_days ?? 0 } };
    case 'annual_days_after':
      return { key: 'types.floor.annual_days', values: { n: floor.annual_days_after ?? 0 } };
    case 'threshold_years':
      return { key: 'types.floor.threshold_years', values: { n: floor.threshold_years ?? 0 } };
    case 'pay_percent':
      return { key: 'types.floor.pay', values: { pay: payPercent(floor.pay_bp) } };
    case 'min_days':
      return { key: 'types.floor.min_days', values: { n: floor.min_days ?? 1 } };
    case 'max_days':
      return floor.max_days === null ? { key: 'types.floor.max_days_none' } : { key: 'types.floor.max_days', values: { n: floor.max_days } };
    case 'min_service_days':
      return floor.min_service_days === 0
        ? { key: 'types.floor.min_service_days_none' }
        : { key: 'types.floor.min_service_days', values: { n: floor.min_service_days } };
    case 'gender':
      return { key: floor.gender === 'MALE' || floor.gender === 'FEMALE' ? `types.floor.gender_${floor.gender}` : 'types.floor.gender_none' };
    case 'paper':
      return floor.paper_after_days === null
        ? { key: 'types.floor.paper_none' }
        : { key: 'types.floor.paper_after', values: { n: floor.paper_after_days } };
    default:
      return { key: `types.floor.${field}` };
  }
}

// --- the company's own type ----------------------------------------------------------------------------

/** `co_` and then 1–27 of `a-z`, `0-9`, `_` (backend `types::is_company_code`). */
export const COMPANY_CODE = /^co_[a-z0-9_]{1,27}$/;

/** The rule set of the audience picker (the same rules as the request designer's `AudienceTab`). */
export interface AudienceValues {
  mode: 'all' | 'rules';
  legal_entity_ids: string[];
  org_unit_ids: string[];
  min_service_months: string;
  role_codes: string[];
  /** Employee groups (T-0172): a member of any of them passes this rule. */
  group_ids: string[];
  include: string[];
  exclude: string[];
}

export const ALL_EMPLOYEES: AudienceValues = {
  mode: 'all',
  legal_entity_ids: [],
  org_unit_ids: [],
  min_service_months: '',
  role_codes: [],
  group_ids: [],
  include: [],
  exclude: [],
};

/** A saved audience → the picker's values (null = every active employee). */
export function audienceValuesOf(audience: LeaveAudience | null | undefined): AudienceValues {
  if (audienceKind(audience) === 'ALL') return ALL_EMPLOYEES;
  return {
    mode: 'rules',
    legal_entity_ids: [...(audience?.legal_entity_ids ?? [])],
    org_unit_ids: [...(audience?.org_unit_ids ?? [])],
    min_service_months: audience?.min_service_months ? String(audience.min_service_months) : '',
    role_codes: [...(audience?.role_codes ?? [])],
    group_ids: [...(audience?.group_ids ?? [])],
    include: [...(audience?.include ?? [])],
    exclude: [...(audience?.exclude ?? [])],
  };
}

/** The picker's values → the contract's audience: null = every active employee; `undefined` when the months are not 1–600. */
export function toLeaveAudience(values: AudienceValues): LeaveAudience | null | undefined {
  if (values.mode === 'all') return null;
  const text = toLatinDigits(values.min_service_months.trim());
  let months: number | null = null;
  if (text) {
    if (!/^\d{1,3}$/.test(text) || Number(text) < 1 || Number(text) > 600) return undefined;
    months = Number(text);
  }
  return {
    legal_entity_ids: values.legal_entity_ids,
    org_unit_ids: values.org_unit_ids,
    min_service_months: months,
    role_codes: values.role_codes,
    // Not sent when empty (contract): an audience without groups stays as it was.
    ...(values.group_ids.length > 0 ? { group_ids: values.group_ids } : {}),
    include: values.include,
    exclude: values.exclude,
  };
}

export interface CompanyTypeValues {
  name_ar: string;
  name_en: string;
  code: string;
  /** False until HR types the code himself: until then it follows the English name. */
  code_typed: boolean;
  effective_from: string;
  day_count: DayCount;
  paid: boolean;
  max_days: string;
  max_days_per_year: string;
  min_service_days: string;
  once_per_employment: boolean;
  event_rule: EventRule;
  paper_rule: 'NEVER' | 'ALWAYS' | 'AFTER';
  paper_days: string;
  private: boolean;
  self_service: boolean;
  /** T-0254 S1: the type's own request window (the company's by default). */
  request_max_past_days: WindowRule;
  request_max_future_days: WindowRule;
  /** T-0253: a request of the type may be for half a day (when the company switch is on too). */
  half_day_allowed: boolean;
}

export type CompanyTypeField =
  | 'name_ar'
  | 'name_en'
  | 'code'
  | 'effective_from'
  | 'max_days'
  | 'max_days_per_year'
  | 'min_service_days'
  | 'paper_days'
  | 'request_max_past_days'
  | 'request_max_future_days';

export function emptyCompanyType(today: string): CompanyTypeValues {
  return {
    name_ar: '',
    name_en: '',
    code: '',
    code_typed: false,
    effective_from: today,
    day_count: 'WORKING',
    paid: true,
    max_days: '',
    max_days_per_year: '',
    min_service_days: '0',
    once_per_employment: false,
    event_rule: 'NONE',
    paper_rule: 'NEVER',
    paper_days: '',
    private: false,
    self_service: true,
    request_max_past_days: COMPANY_RULE,
    request_max_future_days: COMPANY_RULE,
    half_day_allowed: false,
  };
}

/** "Training leave" → `co_training_leave` (the code a company type is known by in reports and approval rules). */
export function codeFromName(nameEn: string): string {
  const slug = nameEn
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '_')
    .replace(/^_+|_+$/g, '')
    .slice(0, 27)
    .replace(/_+$/g, '');
  return slug ? `co_${slug}` : '';
}

function dayLimit(text: string, errors: Errors<CompanyTypeField>, field: CompanyTypeField) {
  const value = optionalInt(text);
  if (value !== null && (Number.isNaN(value) || value < 1 || value > 366)) errors[field] = 'leave:types.dayRange';
}

export function validateCompanyType(values: CompanyTypeValues): Errors<CompanyTypeField> {
  const errors: Errors<CompanyTypeField> = {};
  if (!values.name_ar.trim()) errors.name_ar = REQUIRED;
  if (!values.name_en.trim()) errors.name_en = REQUIRED;
  if (!values.code.trim()) errors.code = REQUIRED;
  else if (!COMPANY_CODE.test(values.code.trim())) errors.code = 'leave:types.create.codeInvalid';
  if (!values.effective_from) errors.effective_from = REQUIRED;
  else if (!isCivilDate(values.effective_from)) errors.effective_from = 'leave:form.dateInvalid';
  dayLimit(values.max_days, errors, 'max_days');
  dayLimit(values.max_days_per_year, errors, 'max_days_per_year');
  const perRequest = whole(values.max_days);
  const perYear = whole(values.max_days_per_year);
  if (!errors.max_days_per_year && perRequest !== null && perYear !== null && perYear < perRequest) {
    errors.max_days_per_year = 'leave:types.create.yearBelowRequest';
  }
  const service = optionalInt(values.min_service_days);
  if (service === null) errors.min_service_days = REQUIRED;
  else if (Number.isNaN(service) || service > 36_600) errors.min_service_days = 'leave:types.wholeNumber';
  if (values.paper_rule === 'AFTER') {
    const days = optionalInt(values.paper_days);
    if (days === null) errors.paper_days = REQUIRED;
    else if (Number.isNaN(days) || days < 1 || days > 366) errors.paper_days = 'leave:types.paperRange';
  }
  for (const field of ['request_max_past_days', 'request_max_future_days'] as const) {
    const problem = windowRuleError(values[field]);
    if (problem) errors[field] = problem;
  }
  return errors;
}

export function toCreateInput(values: CompanyTypeValues, audience: LeaveAudience | null): LeaveTypeCreateInput {
  return {
    code: values.code.trim(),
    name_ar: values.name_ar.trim(),
    name_en: values.name_en.trim(),
    effective_from: values.effective_from,
    day_count: values.day_count,
    pay_bp: values.paid ? 10_000 : 0,
    max_days: optionalInt(values.max_days),
    max_days_per_year: optionalInt(values.max_days_per_year),
    once_per_employment: values.once_per_employment,
    min_service_days: optionalInt(values.min_service_days) ?? 0,
    event_rule: values.event_rule,
    paper_after_days: values.paper_rule === 'NEVER' ? null : values.paper_rule === 'ALWAYS' ? 0 : optionalInt(values.paper_days),
    private: values.private,
    self_service: values.self_service,
    request_max_past_days: windowRuleValue(values.request_max_past_days),
    request_max_future_days: windowRuleValue(values.request_max_future_days),
    half_day_allowed: values.half_day_allowed,
    audience,
  };
}

/** The server's refusals of a new company type, by form field (`code` DUPLICATE = the company has that code). */
export function companyTypeServerErrors(details: ReadonlyArray<{ field: string; code: string }>): Errors<CompanyTypeField> {
  const errors: Errors<CompanyTypeField> = {};
  for (const { field, code } of details) {
    if (field === 'code') errors.code = code === 'DUPLICATE' ? 'leave:types.create.codeTaken' : 'leave:types.create.codeInvalid';
    else if (field === 'paper_after_days') errors.paper_days = 'leave:types.paperRange';
    else if (field === 'request_max_past_days' || field === 'request_max_future_days') errors[field] = 'leave:window.daysRange';
    else if (['name_ar', 'name_en', 'effective_from', 'max_days', 'max_days_per_year', 'min_service_days'].includes(field)) {
      errors[field as CompanyTypeField] = code === 'OUT_OF_RANGE' ? 'leave:error.OUT_OF_RANGE' : 'leave:form.invalid';
    }
  }
  return errors;
}
