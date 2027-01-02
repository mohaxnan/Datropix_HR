import type { Schemas } from '@datropix/api-client';

/**
 * The facts a path condition may ask about, as the server lists them (`approvals::fact_catalog`, T-0236 A2 + A2b).
 * A test holds a name in both languages for each of them.
 */

type Fact = Schemas['ConditionFact'];
type ValueType = Fact['value_type'];
/** A plain type, the codes of a fixed list, or the record an id points at. */
type Entry = ValueType | readonly string[] | { reference: NonNullable<Fact['reference']>; list?: true };

export const BUILTIN_FACTS: Readonly<Record<string, Readonly<Record<string, Entry>>>> = {
  leave: {
    leave_type_code: { reference: 'LEAVE_TYPE' },
    days: 'NUMBER',
  },
  attendance_correction: {
    work_date: 'DATE',
  },
  short_absence: {
    work_date: 'DATE',
    from_time: 'TIME',
    to_time: 'TIME',
    minutes: 'NUMBER',
    month_minutes: 'NUMBER',
    limit_minutes: 'NUMBER',
  },
  overtime_request: {
    work_date: 'DATE',
    minutes: 'NUMBER',
    worked_minutes: 'NUMBER',
  },
  'time.device_binding': {
    platform: ['IOS', 'ANDROID'],
    label: 'TEXT',
  },
  attendance_review: {
    month: 'TEXT',
    legal_entity_name_ar: 'TEXT',
    legal_entity_name_en: 'TEXT',
    employee_count: 'NUMBER',
    pay_group_name_ar: 'TEXT',
    pay_group_name_en: 'TEXT',
    left_out: 'YES_NO',
    days_with_punches: 'NUMBER',
  },
  business_trip: {
    city: 'TEXT',
    first_day: 'DATE',
    last_day: 'DATE',
    days: 'NUMBER',
    allowances: 'TEXT',
  },
  payroll_run: {
    month: 'TEXT',
    legal_entity_name_ar: 'TEXT',
    legal_entity_name_en: 'TEXT',
    employee_count: 'NUMBER',
    gross_total: 'AMOUNT',
    deduction_total: 'AMOUNT',
    net_total: 'AMOUNT',
    left_out_people: 'NUMBER',
    paid_net_total: 'AMOUNT',
    earlier_salary_people: 'NUMBER',
    earlier_salary_total: 'AMOUNT',
    above_half_count: 'NUMBER',
    above_half_total: 'AMOUNT',
    outside_run_people: 'NUMBER',
    outside_run_total: 'AMOUNT',
    outside_run_excess_people: 'NUMBER',
    outside_run_excess: 'AMOUNT',
    attendance_left_out_people: 'NUMBER',
    attendance_left_out_days: 'NUMBER',
    attendance_unconfirmed_people: 'NUMBER',
    attendance_unconfirmed_sheets: 'NUMBER',
    attendance_unconfirmed_overtime_minutes: 'NUMBER',
    raises_without_past_count: 'NUMBER',
  },
  loan: {
    kind: ['LOAN', 'ADVANCE'],
    principal: 'AMOUNT',
    installment_count: 'NUMBER',
    monthly_amount: 'AMOUNT',
    first_month: 'MONTH',
    installment_share_bp: 'SHARE_BP',
    installment_share_band: ['WITHIN_LIMIT', 'ABOVE_LIMIT', 'UP_TO_A_THIRD', 'ABOVE_A_THIRD'],
    warnings: 'TEXT',
  },
  loan_change: {
    kind: ['POSTPONE', 'RESCHEDULE', 'SETTLE'],
    loan_id: { reference: 'LOAN' },
    months: 'TEXT',
    postponed_amount: 'AMOUNT',
    from_month: 'MONTH',
    last_month: 'MONTH',
    installment_count: 'NUMBER',
    monthly_amount: 'AMOUNT',
    settle_amount: 'AMOUNT',
    effect: ['FULL', 'FEWER_INSTALLMENTS', 'SMALLER_INSTALLMENTS'],
    intended_on: 'DATE',
  },
  eos_settlement: {
    termination_type: ['CONTRACT_END', 'EMPLOYER_TERMINATION', 'ART_80_DISMISSAL', 'ART_81_EMPLOYEE_EXIT', 'RESIGNATION', 'RETIREMENT', 'DEATH', 'FORCE_MAJEURE', 'RESIGNATION_ART_87', 'ART_77_UNLAWFUL', 'PROBATION', 'MUTUAL_AGREEMENT', 'CLOSURE'],
    service_days: 'NUMBER',
    net_amount: 'AMOUNT',
    award_below_calculated: 'AMOUNT',
    leave_below_calculated: 'AMOUNT',
    award_calculated: 'AMOUNT',
    award_edited: 'AMOUNT',
    leave_calculated: 'AMOUNT',
    leave_edited: 'AMOUNT',
    settlement_additions: 'AMOUNT',
    settlement_deductions: 'AMOUNT',
    attendance_to_pay: 'AMOUNT',
    attendance_to_take: 'AMOUNT',
    attendance_days_left_out: 'NUMBER',
    attendance_left_out_to_pay: 'AMOUNT',
    attendance_left_out_to_take: 'AMOUNT',
    award_by_formula: 'AMOUNT',
    award_raised_to_rules: 'AMOUNT',
    leave_by_formula: 'AMOUNT',
    leave_raised_to_rules: 'AMOUNT',
    compensation_by_formula: 'AMOUNT',
    compensation_raised_to_rules: 'AMOUNT',
    formulas_not_worked_out: 'NUMBER',
    earlier_months_paid_less: 'AMOUNT',
    earlier_months_in_settlement: 'NUMBER',
    earlier_months_paid_outside: 'NUMBER',
  },
  custody_request: {
    kind: ['ISSUE', 'RETURN'],
    category: ['LAPTOP', 'PHONE', 'VEHICLE', 'ACCESS_CARD', 'SIM_CARD', 'KEY', 'TOOL', 'UNIFORM', 'OTHER'],
  },
  letter: {
    letter_type: ['SALARY_CERTIFICATE', 'EXPERIENCE', 'NOC', 'EMBASSY', 'SALARY_TRANSFER'],
    language: ['AR', 'EN'],
  },
  discipline_penalty: {
    violation_code: { reference: 'VIOLATION' },
    occurrence: 'NUMBER',
    penalty_kind: ['WRITTEN_WARNING', 'DEDUCTION', 'SUSPENSION', 'DISMISSAL_WITH_AWARD', 'DISMISSAL_WITHOUT_AWARD', 'WITHHOLD_RAISE', 'DEFER_PROMOTION'],
    deduction_amount: 'AMOUNT',
  },
  violation_report: {
    violation_code: { reference: 'VIOLATION' },
    severity: ['LOW', 'MEDIUM', 'HIGH'],
  },
  leave_change: {
    leave_request_id: 'TEXT',
    kind: ['CANCEL', 'EARLY_RETURN', 'EXTEND', 'CONFIRM_RETURN'],
    leave_type_code: { reference: 'LEAVE_TYPE' },
    days: 'NUMBER',
    start_date: 'DATE',
    end_date_before: 'DATE',
    end_date_after: 'DATE',
    return_date: 'DATE',
    pay_may_differ: 'YES_NO',
  },
  flight_ticket: { ticket_year: 'NUMBER', ticket_count: 'NUMBER', family_members: 'NUMBER', hire_date: 'DATE', ticket_paid_this_year: 'YES_NO' },
  resignation: {
    last_working_day: 'DATE',
    notice_required_days: 'NUMBER',
    notice_given_days: 'NUMBER',
    notice_shortfall_days: 'NUMBER',
  },
};

const EMPLOYEE_FACTS: Readonly<Record<string, Entry>> = {
  legal_entity_id: { reference: 'LEGAL_ENTITY' },
  org_unit_id: { reference: 'ORG_UNIT' },
  work_location_id: { reference: 'WORK_LOCATION' },
  position_id: { reference: 'POSITION' },
  manager_id: { reference: 'EMPLOYEE' },
  contract_type: ['FIXED', 'INDEFINITE'],
  service_months: 'NUMBER',
  in_probation: 'YES_NO',
  org_unit_ids: { reference: 'ORG_UNIT', list: true },
  manager_ids_above: { reference: 'EMPLOYEE', list: true },
  group_ids: { reference: 'EMPLOYEE_GROUP', list: true },
};

const PRESENCE = ['is_set', 'is_not_set'];
const RANGE = ['eq', 'ne', 'lt', 'lte', 'gt', 'gte'];
const LIST = ['eq', 'ne', 'in', 'not_in', ...PRESENCE];
const OPERATORS: Record<ValueType, string[]> = {
  NUMBER: [...RANGE, 'in', 'not_in', ...PRESENCE],
  AMOUNT: [...RANGE, 'in', 'not_in', ...PRESENCE],
  SHARE_BP: [...RANGE, 'in', 'not_in', ...PRESENCE],
  DATE: [...RANGE, ...PRESENCE],
  MONTH: [...RANGE, ...PRESENCE],
  TIME: [...RANGE, ...PRESENCE],
  CODE: LIST,
  REFERENCE: LIST,
  YES_NO: ['eq', 'ne', ...PRESENCE],
  TEXT: PRESENCE,
  REFERENCE_LIST: ['has_any', 'has_none', ...PRESENCE],
};

const SEVERITY_NAMES: Record<string, [string, string]> = { LOW: ['منخفضة', 'Low'], MEDIUM: ['متوسطة', 'Medium'], HIGH: ['عالية', 'High'] };

function fixed(source: Fact['source'], key: string, entry: Entry): Fact {
  const reference = typeof entry === 'object' && 'reference' in entry ? entry : null;
  const codes = Array.isArray(entry) ? (entry as readonly string[]) : [];
  const value_type: ValueType = typeof entry === 'string' ? entry : reference ? (reference.list ? 'REFERENCE_LIST' : 'REFERENCE') : 'CODE';
  return {
    field: `${source === 'EMPLOYEE' ? 'employee' : 'request'}.${key}`,
    source,
    key,
    value_type,
    // Groups are asked about by name only.
    operators: key === 'group_ids' ? ['has_any', 'has_none'] : OPERATORS[value_type],
    reference: reference?.reference ?? null,
    // The severities are a list of the company: the server sends their names (T-0327).
    options: codes.map((code) => ({ code, label_ar: key === 'severity' ? (SEVERITY_NAMES[code]?.[0] ?? null) : null, label_en: key === 'severity' ? (SEVERITY_NAMES[code]?.[1] ?? null) : null })),
    field_type: null,
    label_ar: null,
    label_en: null,
  };
}

function ofField(field: Schemas['FormField']): Fact[] {
  const types: Partial<Record<Schemas['FieldType'], ValueType>> = { NUMBER: 'NUMBER', DATE: 'NUMBER', DATE_RANGE: 'NUMBER', AMOUNT: 'AMOUNT', SINGLE_CHOICE: 'CODE', YES_NO: 'YES_NO' };
  const value_type = types[field.field_type];
  if (!value_type || !field.key) return [];
  return [
    {
      ...fixed('REQUEST', field.key, value_type === 'CODE' ? [] : value_type),
      options: (field.options ?? []).map((option) => ({ code: option.code ?? '', label_ar: option.label_ar, label_en: option.label_en })),
      field_type: field.field_type,
      label_ar: field.label_ar,
      label_en: field.label_en,
    },
  ];
}

/** The mock's built-in types have codes of their own (`leave.annual`); the server's code is the key of its list. */
function builtin(type: Pick<Schemas['RequestType'], 'code' | 'module'>) {
  return BUILTIN_FACTS[type.module === 'leave' ? 'leave' : type.module === 'letters' ? 'letter' : type.code];
}

export function conditionFacts(type: Pick<Schemas['RequestType'], 'code' | 'module'>, fields: readonly Schemas['FormField'][]): Schemas['ConditionFactCatalogue'] {
  const own = builtin(type);
  const all = (source: Fact['source'], entries: Readonly<Record<string, Entry>>) => Object.entries(entries).map(([key, entry]) => fixed(source, key, entry));
  return {
    facts: [...all('REQUEST', own ?? {}), ...fields.flatMap(ofField), fixed('REQUEST', 'on_behalf', 'YES_NO'), ...all('EMPLOYEE', EMPLOYEE_FACTS)],
    open_request_facts: !own && !type.module && fields.length === 0,
  };
}

interface Leaf {
  field: string;
  op: string;
  value?: unknown;
}

/** What the server refuses in a new or changed condition, by leaf (`fact_catalog::problems`; ids and codes: only their shape). */
export function conditionProblems(type: Pick<Schemas['RequestType'], 'code' | 'module'>, condition: unknown, path = 'condition'): Array<{ field: string; code: string }> {
  if (!condition || typeof condition !== 'object') return [];
  for (const join of ['all', 'any']) {
    const items = (condition as Record<string, unknown>)[join];
    if (Array.isArray(items)) return items.flatMap((item, index) => conditionProblems(type, item, `${path}.${join}[${index}]`));
  }
  const { field, op, value } = condition as Leaf;
  if (field.startsWith('request.') && !builtin(type)) return [];
  const fact = conditionFacts(type, []).facts.find((candidate) => candidate.field === field);
  if (!fact) return [{ field: `${path}.field`, code: 'UNKNOWN_FACT' }];
  if (!fact.operators.includes(op)) return [{ field: `${path}.op`, code: 'NOT_FOR_THIS_FACT' }];
  if (PRESENCE.includes(op)) return [];
  const wanted = ['NUMBER', 'AMOUNT', 'SHARE_BP'].includes(fact.value_type) ? 'number' : fact.value_type === 'YES_NO' ? 'boolean' : 'string';
  const uuid = fact.reference && fact.reference !== 'LEAVE_TYPE' && fact.reference !== 'VIOLATION';
  const fits = (one: unknown) => typeof one === wanted && one !== '' && (!uuid || /^[0-9a-f-]{36}$/i.test(String(one)));
  return (Array.isArray(value) ? value : [value]).every(fits) ? [] : [{ field: `${path}.value`, code: 'INVALID_VALUE' }];
}
