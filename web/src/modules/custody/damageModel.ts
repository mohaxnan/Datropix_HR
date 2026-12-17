import { parseSar, sarInputValue } from '@/modules/payroll/payrollModel';
import type { Errors } from './custodyModel';
import type {
  Assignment,
  DamageCase,
  DamageDecisionInput,
  DamageUpdate,
  ObjectionAnswerInput,
  ObjectionInput,
  ObjectionOutcome,
  PaymentInput,
  WaiveInput,
} from './custodyTypes';

/** Contract limits (T-0154 B3, `crates/custody/src/damage.rs`). */
export const DAMAGE_TEXT_MIN = 10;
export const DAMAGE_TEXT_MAX = 1000;
export const REFERENCE_MAX = 60;
/**
 * The time to object inside the company, as the server counts it today (`OBJECTION_WORKING_DAYS`). The one place of this
 * number: the next server PR makes it a company value. After the decision only the server's `objection_deadline` is shown.
 */
export const OBJECTION_WORKING_DAYS = 15;

/** The item came back damaged, not at all, or without all that went with it, and nobody opened a case yet. */
export function needsDamageCase(item: Assignment): boolean {
  if (item.status !== 'RETURNED' || item.damage_case) return false;
  return item.condition_in === 'LOST' || item.condition_in === 'DAMAGED' || (item.accessories_missing ?? []).length > 0;
}

/** Where a case stands, for the badge and for what can be done. */
export type DamageStage = 'UNDECIDED' | 'CAN_OBJECT' | 'OBJECTED' | 'DUE' | 'NOT_CHARGED' | 'RECOVERED' | 'WAIVED';

export function damageStageOf(item: DamageCase): DamageStage {
  if (item.status === 'OPEN') return 'UNDECIDED';
  if (item.status !== 'CHARGED') return item.status;
  if (item.objection?.status === 'SUBMITTED') return 'OBJECTED';
  return item.may_object ? 'CAN_OBJECT' : 'DUE';
}

const textError = (text: string, min = 1): string | null =>
  text === '' ? 'form.required' : text.length < min ? 'damage.error.short' : text.length > DAMAGE_TEXT_MAX ? 'form.tooLong' : null;

// ---- the facts ---------------------------------------------------------------------------------

export interface DamageFactsValues {
  description: string;
  estimated_cost: string;
}

export const factsOf = (item: DamageCase | null): DamageFactsValues => ({
  description: item?.description ?? '',
  estimated_cost: item ? sarInputValue(item.estimated_cost) : '',
});

export function validateFacts(values: DamageFactsValues): { errors: Errors<keyof DamageFactsValues>; body: DamageUpdate | null } {
  const errors: Errors<keyof DamageFactsValues> = {};
  const description = values.description.trim();
  const problem = textError(description, DAMAGE_TEXT_MIN);
  if (problem) errors.description = problem;
  const cost = parseSar(values.estimated_cost);
  if (cost === null) errors.estimated_cost = values.estimated_cost.trim() ? 'damage.error.amount' : 'form.required';
  return Object.keys(errors).length > 0 || cost === null ? { errors, body: null } : { errors, body: { description, estimated_cost: cost } };
}

// ---- the decision ------------------------------------------------------------------------------

/** The three answers HR chooses from; the first two ask the employee for an amount. */
export const DAMAGE_CHOICES = ['PAYROLL', 'DIRECT', 'NO_CHARGE'] as const;
export type DamageChoice = (typeof DAMAGE_CHOICES)[number];

export interface DecisionValues {
  choice: DamageChoice | '';
  amount: string;
  reason: string;
}

export function validateDecision(values: DecisionValues, cost: number): { errors: Errors<keyof DecisionValues>; body: DamageDecisionInput | null } {
  const errors: Errors<keyof DecisionValues> = {};
  if (!values.choice) errors.choice = 'damage.error.choose';
  const charges = values.choice === 'PAYROLL' || values.choice === 'DIRECT';
  const amount = charges ? parseSar(values.amount) : null;
  if (charges && amount === null) errors.amount = values.amount.trim() ? 'damage.error.amount' : 'form.required';
  else if (amount !== null && amount > cost) errors.amount = 'damage.error.aboveCost';
  const reason = values.reason.trim();
  const problem = textError(reason);
  if (problem) errors.reason = problem;
  if (Object.keys(errors).length > 0 || !values.choice) return { errors, body: null };
  return {
    errors,
    body: values.choice === 'NO_CHARGE' ? { outcome: 'NO_CHARGE', reason } : { outcome: 'CHARGE', charge_amount: amount, recovery: values.choice, reason },
  };
}

// ---- the objection and its answer --------------------------------------------------------------

export function validateObjection(text: string): { errors: Errors<'text'>; body: ObjectionInput | null } {
  const problem = textError(text.trim());
  return problem ? { errors: { text: problem }, body: null } : { errors: {}, body: { text: text.trim() } };
}

export const OBJECTION_OUTCOMES: readonly ObjectionOutcome[] = ['ACCEPTED', 'REDUCED', 'REJECTED'];

export interface AnswerValues {
  outcome: ObjectionOutcome | '';
  amount: string;
  reason: string;
}

export function validateAnswer(values: AnswerValues, due: number): { errors: Errors<keyof AnswerValues>; body: ObjectionAnswerInput | null } {
  const errors: Errors<keyof AnswerValues> = {};
  if (!values.outcome) errors.outcome = 'damage.error.choose';
  const amount = values.outcome === 'REDUCED' ? parseSar(values.amount) : null;
  if (values.outcome === 'REDUCED') {
    if (amount === null) errors.amount = values.amount.trim() ? 'damage.error.amount' : 'form.required';
    else if (amount >= due) errors.amount = 'damage.error.notReduced';
  }
  const reason = values.reason.trim();
  const problem = textError(reason);
  if (problem) errors.reason = problem;
  if (Object.keys(errors).length > 0 || !values.outcome) return { errors, body: null };
  return { errors, body: values.outcome === 'REDUCED' ? { outcome: 'REDUCED', amount, reason } : { outcome: values.outcome, reason } };
}

// ---- closing a charge --------------------------------------------------------------------------

export function validateWaiver(reason: string): { errors: Errors<'reason'>; body: WaiveInput | null } {
  const problem = textError(reason.trim());
  return problem ? { errors: { reason: problem }, body: null } : { errors: {}, body: { reason: reason.trim() } };
}

export interface PaymentValues {
  paid_on: string;
  reference: string;
}

/** The whole rest is recorded, as it stood on the screen: the server refuses another amount. */
export function validatePayment(
  values: PaymentValues,
  { remaining, today }: { remaining: number; today: string },
): { errors: Errors<keyof PaymentValues>; body: PaymentInput | null } {
  const errors: Errors<keyof PaymentValues> = {};
  if (!/^\d{4}-\d{2}-\d{2}$/.test(values.paid_on)) errors.paid_on = 'form.required';
  else if (values.paid_on > today) errors.paid_on = 'error.future';
  if (values.reference.trim().length > REFERENCE_MAX) errors.reference = 'form.tooLong';
  if (Object.keys(errors).length > 0) return { errors, body: null };
  return { errors, body: { amount: remaining, paid_on: values.paid_on, reference: values.reference.trim() || null } };
}
