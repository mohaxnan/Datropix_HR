import type { Schemas } from '@datropix/api-client';
import type { ConditionOp, ConditionRow } from '../approvalsForms';
import type { FormField } from '../approvalsTypes';
import { FACT_CODES, factLabelOf } from '../requestFacts';
import { allowedOps } from './conditionInputs';

/**
 * What a path condition may ask about (T-0236 A2, A2b): the server's catalogue of one request type, put into words.
 * Pure rules; `conditionNames.ts` reads the lists the ids come from.
 */

export type ConditionFact = Schemas['ConditionFact'];
export type FactReference = Schemas['FactReference'];

/** The name of a request type in the words of `fact.*`: every leave type carries the facts of `leave`. */
export function factKindOf(type: { code: string; module?: string | null }): string {
  return type.module === 'leave' ? 'leave' : type.module === 'letters' ? 'letter' : type.code;
}

/** Most asked first: the person's place in the company, then his contract. What is not listed follows in the server's order. */
const EMPLOYEE_ORDER: readonly string[] = [
  'org_unit_id',
  'org_unit_ids',
  'work_location_id',
  'position_id',
  'group_ids',
  'manager_id',
  'manager_ids_above',
  'legal_entity_id',
  'contract_type',
  'service_months',
  'in_probation',
];
const EMPLOYEE_KEYS = new Set(EMPLOYEE_ORDER);

/** Request facts worded here: not on the request's page, or shown there together with another one. */
const OWN_WORDS: Readonly<Record<string, readonly string[]>> = {
  leave: ['leave_type_code'],
  leave_change: ['leave_type_code'],
  short_absence: ['from_time', 'to_time', 'minutes', 'month_minutes', 'limit_minutes'],
  overtime_request: ['minutes', 'worked_minutes'],
  'time.device_binding': ['platform', 'label'],
  loan_change: ['loan_id'],
  payroll_run: ['attendance_unconfirmed_overtime_minutes'],
  resignation: ['last_working_day', 'notice_required_days', 'notice_given_days', 'notice_shortfall_days'],
};

/** The i18n key of a fact's name; null for a form field (it has its own label) and for a fact nobody gave a name yet. */
export function factNameKey(kind: string, { source, key }: Pick<ConditionFact, 'source' | 'key'>): string | null {
  if (source === 'EMPLOYEE') return EMPLOYEE_KEYS.has(key) ? `rd.cond.employee.${key}` : null;
  if (key === 'on_behalf') return 'rd.cond.on_behalf';
  // A code like `time.device_binding` would read as two levels of keys.
  if (OWN_WORDS[kind]?.includes(key)) return `rd.cond.request.${kind.replace('.', '_')}.${key}`;
  const label = factLabelOf(kind, key);
  return label ? `fact.label.${label}` : null;
}

const CODE_WORDS: Readonly<Record<string, keyof typeof FACT_CODES>> = {
  'loan.kind': 'loanKind',
  'loan.installment_share_band': 'shareBand',
  'loan_change.kind': 'loanChange',
  'loan_change.effect': 'settleEffect',
  'eos_settlement.termination_type': 'terminationType',
  'custody_request.kind': 'custodyKind',
  'custody_request.category': 'custodyCategory',
  'letter.letter_type': 'letterType',
  'letter.language': 'letterLanguage',
  'discipline_penalty.penalty_kind': 'penaltyKind',
  'violation_report.severity': 'severity',
  'leave_change.kind': 'leaveChange',
};

/** The i18n key of one code of a fixed list; null when no screen has a word for it. */
export function codeNameKey(kind: string, { source, key }: Pick<ConditionFact, 'source' | 'key'>, code: string): string | null {
  if (source === 'EMPLOYEE') return key === 'contract_type' && (code === 'FIXED' || code === 'INDEFINITE') ? `rd.cond.contract.${code}` : null;
  if (kind === 'time.device_binding' && (code === 'IOS' || code === 'ANDROID')) return `rd.cond.platform.${code}`;
  const group = CODE_WORDS[`${kind}.${key}`];
  return group && (FACT_CODES[group] as readonly string[]).includes(code) ? `fact.value.${group}.${code}` : null;
}

/** The facts a new condition may be built on, in the order to show them. */
export function offeredFacts(kind: string, facts: readonly ConditionFact[]): { employee: ConditionFact[]; request: ConditionFact[]; form: ConditionFact[] } {
  const place = ({ key }: ConditionFact) => EMPLOYEE_ORDER.indexOf(key);
  return {
    employee: facts.filter((fact) => fact.source === 'EMPLOYEE' && factNameKey(kind, fact)).sort((a, b) => place(a) - place(b)),
    request: facts.filter((fact) => fact.source === 'REQUEST' && !fact.field_type && factNameKey(kind, fact) && !/_name_(ar|en)$/.test(fact.key)),
    form: facts.filter((fact) => fact.field_type),
  };
}

const PRESENCE: readonly string[] = ['is_set', 'is_not_set'];

/** The operators to offer: those of the fact that a person can fill in and that do not say the same twice. */
export function offeredOps(fact: ConditionFact, formField: FormField | null): ConditionOp[] {
  const ops = fact.operators as ConditionOp[];
  if (formField) return allowedOps(formField).filter((op) => ops.includes(op));
  switch (fact.value_type) {
    case 'NUMBER':
    case 'AMOUNT':
    case 'SHARE_BP':
      return ops.filter((op) => op !== 'in' && op !== 'not_in');
    case 'YES_NO':
      return ops.filter((op) => op === 'eq');
    case 'REFERENCE':
      // No list names the loans of a company.
      return fact.reference === 'LOAN' ? ops.filter((op) => PRESENCE.includes(op)) : ops;
    default:
      return ops;
  }
}

const WRITTEN = new Set<ConditionFact['value_type']>(['CODE', 'REFERENCE', 'REFERENCE_LIST', 'DATE', 'MONTH', 'TIME']);

/** A value of `fact` is text, also when it looks like a number. */
export const isWritten = (fact: ConditionFact): boolean => WRITTEN.has(fact.value_type);

/** A new row on `fact`: the operator stays when it fits. */
export function rowOn(fact: ConditionFact, ops: readonly ConditionOp[], op: ConditionOp): ConditionRow {
  return { field: fact.field, op: ops.includes(op) ? op : ops[0]!, value: '', ...(isWritten(fact) ? { text: true as const } : {}) };
}

/** The form fields as facts: what is known when the catalogue cannot be read. */
export function factsOfForm(fields: readonly FormField[]): ConditionFact[] {
  return fields.map((field) => ({
    field: `request.${field.key}`,
    source: 'REQUEST',
    key: field.key!,
    value_type: field.field_type === 'AMOUNT' ? 'AMOUNT' : field.field_type === 'SINGLE_CHOICE' ? 'CODE' : field.field_type === 'YES_NO' ? 'YES_NO' : 'NUMBER',
    operators: [...allowedOps(field)],
    reference: null,
    options: (field.options ?? []).map((option) => ({ code: option.code ?? '', label_ar: option.label_ar, label_en: option.label_en })),
    field_type: field.field_type,
    label_ar: field.label_ar,
    label_en: field.label_en,
  }));
}
