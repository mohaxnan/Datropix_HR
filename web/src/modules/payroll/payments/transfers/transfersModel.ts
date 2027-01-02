import { toLatinDigits } from '@/lib/digits';
import type { Schemas, operations } from '@datropix/api-client';
import { isCivilDate } from '@datropix/date-utils';
import type { ApiFailure } from '@/lib/apiResult';
import { owedBack, reasonProblem } from '../paymentsModel';
import { isMonth } from '../../paths';

/**
 * The salaries of a locked run by way of payment, and the transfers they are paid with (T-0261 S1). Pure. A transfer
 * records what somebody does at the bank or by hand: nothing here sends money.
 */

export type RunPaymentBlocks = Schemas['RunPaymentBlocks'];
export type RunPaymentBlock = Schemas['RunPaymentBlock'];
export type BlockPerson = Schemas['PaymentBlockPerson'];
export type PaymentWay = Schemas['SalaryPaymentWay'];
export type PaymentProblem = Schemas['PaymentProblem'];
export type Transfer = Schemas['PayrollTransfer'];
export type TransferState = Schemas['PayrollTransferState'];
export type TransferAction = Schemas['PayrollTransferAction'];
export type TransferPerson = Schemas['PayrollTransferPerson'];
export type TransferResult = Schemas['PayrollTransferResult'];
export type TransferInput = Schemas['PayrollTransferInput'];
export type TransferPaid = Schemas['PayrollTransferPaid'];
export type TransfersQuery = NonNullable<operations['listPayrollTransfers']['parameters']['query']>;

export const WAYS: readonly PaymentWay[] = ['WAGE_FILE', 'DIRECT', 'PAYROLL_CARD', 'ABROAD', 'CASH', 'NO_WAY', 'CHEQUE'];
export const TRANSFER_STATES: readonly TransferState[] = ['PREPARED', 'PAID', 'CANCELLED'];
export const PROBLEMS: readonly PaymentProblem[] = ['NO_ACCOUNT', 'NO_ID_NUMBER', 'REGISTRATION_UNKNOWN', 'OTHER_WAY_NOW'];

/** One save takes this many people (contract `PayrollTransferInput.payslips`). */
export const MAX_IN_TRANSFER = 5000;
const REFERENCE_MAX = 60;

// --- a block ----------------------------------------------------------------------------------------

/** Not paid and in no transfer: whom a new transfer may take. */
export const inRest = (person: BlockPerson): boolean => person.status === 'DUE' && person.transfer_id === null;
/** The rest without the caller himself: somebody else pays him. */
export const payableOf = (block: RunPaymentBlock): BlockPerson[] => block.people.filter((person) => inRest(person) && !person.is_own);
export const amountOf = (people: readonly { amount: number }[]): number => people.reduce((sum, { amount }) => sum + amount, 0);
export const canDo = (transfer: Transfer, action: TransferAction): boolean => transfer.allowed_actions.includes(action);
/** His own salary is in its bank file: somebody else marks it as paid. The server then offers every step but this one. */
export const ownInFile = (transfer: Transfer): boolean => transfer.state === 'PREPARED' && transfer.file_exported_at !== null && canDo(transfer, 'CANCEL') && !canDo(transfer, 'PAY');
export const withAction = (transfers: readonly Transfer[], action: TransferAction): Transfer[] => transfers.filter((one) => canDo(one, action));

/** How much of a block is paid, by people. Never 100 while somebody is not paid, and never 0 once somebody is. */
export function paidPercent({ paid, to_pay }: Pick<RunPaymentBlock, 'paid' | 'to_pay'>): number {
  if (to_pay.people === 0 || paid.people === 0) return 0;
  if (paid.people >= to_pay.people) return 100;
  return Math.min(99, Math.max(1, Math.round((paid.people / to_pay.people) * 100)));
}

/** Who of a page still has something to put right, by kind. Whoever is paid needs nothing for this month. */
export function problemsOf({ blocks }: Pick<RunPaymentBlocks, 'blocks'>): Array<{ kind: PaymentProblem; people: BlockPerson[] }> {
  const open = blocks.flatMap(({ people }) => people).filter(({ status }) => status === 'DUE');
  return PROBLEMS.map((kind) => ({ kind, people: open.filter(({ problems }) => problems.includes(kind)) })).filter(({ people }) => people.length > 0);
}

/** `?choose=WAGE_FILE`: the people of one block are chosen; another value is ignored. */
export function readChoose(search: string): PaymentWay | null {
  const way = new URLSearchParams(search).get('choose');
  return WAYS.find((one) => one === way) ?? null;
}

/** A salary of a run: of this one, or of an earlier month that is paid with it. */
export type PersonOfRun = Pick<BlockPerson, 'payslip_id' | 'run_id' | 'employee'>;
/** What open corrections of his payslip still take from a person; `gone` = he left, no coming run will. */
export interface Owing {
  person: PersonOfRun;
  amount: number;
  gone: boolean;
}
export function owingOf(people: readonly PersonOfRun[], corrections: Parameters<typeof owedBack>[1]): Owing[] {
  const byRun = new Map([...new Set(people.map((person) => person.run_id))].map((run) => [run, owedBack(run, corrections)]));
  return people.flatMap((person) => {
    const owed = byRun.get(person.run_id)?.get(person.employee.employee_id);
    return owed ? [{ person, ...owed }] : [];
  });
}

// --- the forms --------------------------------------------------------------------------------------

export interface PaidValues {
  paid_on: string;
  reason: string;
  reference: string;
}
export type PaidErrors = Partial<Record<keyof PaidValues, string>>;

/** "It was paid": the day, why it is marked here, and the number of the bank. `monthStart`: first day of the run's month. */
export function paidBody(values: PaidValues, { today, monthStart }: { today: string; monthStart: string }): { errors: PaidErrors; paid?: TransferPaid } {
  const errors: PaidErrors = {};
  const reference = values.reference.trim();
  if (!values.paid_on) errors.paid_on = 'form.required';
  else if (values.paid_on > today) errors.paid_on = 'payments.error.FUTURE_DATE';
  else if (values.paid_on < monthStart) errors.paid_on = 'payments.error.DATE_BEFORE_MONTH';
  const reason = reasonProblem(values.reason);
  if (reason) errors.reason = reason;
  if ([...reference].length > REFERENCE_MAX) errors.reference = 'form.tooLong';
  if (Object.keys(errors).length > 0) return { errors };
  return { errors, paid: { paid_on: values.paid_on, reason: values.reason.trim(), reference: reference || null } };
}

/** What the server says about a field: `paid.paid_on` of a new transfer and `paid_on` of a prepared one are the same field. */
export function fieldErrors(details: ApiFailure['details']): PaidErrors & { planned_on?: string } {
  const fields = ['paid_on', 'reason', 'reference', 'planned_on'] as const;
  return Object.fromEntries(
    details.flatMap(({ field, code }) => {
      const name = fields.find((one) => one === field.replace(/^paid\./, ''));
      if (!name) return [];
      if (code === 'TOO_LONG') return [[name, 'form.tooLong']];
      if (code === 'LENGTH') return [[name, 'payments.error.reasonShort']];
      if (code === 'OUT_OF_RANGE' || code === 'PAST_DATE') return [[name, `transfers.error.${code}`]];
      return [[name, code === 'FUTURE_DATE' || code === 'DATE_BEFORE_MONTH' ? `payments.error.${code}` : 'form.invalid']];
    }),
  );
}

/** What refuses the whole change; the key of its sentence. */
export function wholeProblem(details: ApiFailure['details']): string | null {
  const has = (field: string, code: string) => details.some((one) => one.field === field && one.code === code);
  for (const code of ['CANCELLED', 'NOT_PREPARED'] as const) if (has('state', code)) return `transfers.refused.${code}`;
  if (has('expected_version', 'STALE')) return 'transfers.refused.STALE';
  for (const code of ['RUN_NOT_LOCKED', 'NOT_TRACKED', 'KEY_REUSED'] as const) if (details.some((one) => one.code === code)) return `payments.refused.${code}`;
  if (has('people', 'OWN_SALARY_IN_FILE')) return 'transfers.refused.OWN_SALARY_IN_FILE';
  if (has('acknowledge_bank_file', 'BANK_FILE_EXPORTED')) return 'transfers.refused.BANK_FILE_EXPORTED';
  for (const field of ['people', 'payslips']) if (has(field, 'OWN_SALARY')) return 'transfers.refused.OWN_SALARY';
  if (has('payslips', 'TOO_MANY')) return 'transfers.refused.TOO_MANY';
  for (const code of ['CASH_NOT_EXEMPT', 'NOT_ALLOWED'] as const) if (has('way', code)) return `transfers.refused.${code}`;
  return null;
}

/** Who was refused: `payslips[n]` is a place in the list that was sent, `people[<id>]` an employee of the transfer. By employee id. */
export function refusedBy(details: ApiFailure['details'], sent: readonly BlockPerson[] = []): Map<string, string> {
  return new Map(
    details.flatMap(({ field, code }) => {
      const place = /^payslips\[(\d+)\]$/.exec(field);
      const id = place ? sent[Number(place[1])]?.employee.employee_id : /^people\[([^\]]+)\]$/.exec(field)?.[1];
      return id ? [[id, code] as const] : [];
    }),
  );
}

/** What marking a prepared transfer paid records: everybody in it but the caller, who may be in it with more than one month. */
export function paidWithout(transfer: Pick<Transfer, 'people' | 'amount'>, people: readonly BlockPerson[]) {
  const own = people.filter((person) => person.is_own);
  const ownAmount = amountOf(own);
  return { own: own.length, ownAmount, people: transfer.people - own.length, amount: transfer.amount - ownAmount, onlyOwn: own.length > 0 && own.length === transfer.people };
}

// --- the log ----------------------------------------------------------------------------------------

export interface TransferFilters {
  /** The number of a transfer, or a part of its group's name or of its bank reference. */
  q: string;
  run: string;
  entity: string;
  group: string;
  month: string;
  way: PaymentWay | '';
  state: TransferState | '';
  /** The days of the money, both included. */
  from: string;
  to: string;
}
/** The longest search the server takes. */
export const MAX_SEARCH = 100;
const ID = /^[0-9a-f-]{36}$/i;

export function readTransferFilters(search: string): TransferFilters {
  const params = new URLSearchParams(search);
  const id = (name: string) => (ID.test(params.get(name) ?? '') ? params.get(name)! : '');
  const day = (name: string) => (isCivilDate(params.get(name) ?? '') ? params.get(name)! : '');
  const month = params.get('month') ?? '';
  return {
    q: (params.get('q') ?? '').trim().slice(0, MAX_SEARCH),
    run: id('run'),
    entity: id('entity'),
    group: id('group'),
    month: isMonth(month) ? month : '',
    way: WAYS.find((one) => one === params.get('way')) ?? '',
    state: TRANSFER_STATES.find((one) => one === params.get('state')) ?? '',
    from: day('from'),
    to: day('to'),
  };
}

/** The server knows the number of a transfer in Latin digits; a name is searched as it is written. */
function searchText(q: string): string {
  const latin = toLatinDigits(q);
  return /^#?\d+$/.test(latin) ? latin : q;
}

/** The filters as the server takes them. */
export const transfersQuery = ({ q, run, entity, group, month, way, state, from, to }: TransferFilters): TransfersQuery => ({
  q: searchText(q) || undefined,
  run_id: run || undefined,
  legal_entity_id: entity || undefined,
  pay_group_id: group || undefined,
  month: month || undefined,
  way: way || undefined,
  state: state || undefined,
  from: from || undefined,
  to: to || undefined,
});

export const transferSearch = (filters: Partial<TransferFilters>): string => {
  const query = new URLSearchParams(Object.entries(filters).filter(([, value]) => value)).toString();
  return query ? `?${query}` : '';
};

/** The steps of a transfer as it keeps them, the newest first. A planned day that was changed leaves no stamp. */
export type TransferStep = { kind: 'CREATED' | 'EXPORTED' | 'PAID' | 'CANCELLED'; at: string; by: Transfer['created_by'] };
export function stepsOf(transfer: Transfer): TransferStep[] {
  const steps: TransferStep[] = [{ kind: 'CREATED', at: transfer.created_at, by: transfer.created_by }];
  if (transfer.file_exported_at) steps.push({ kind: 'EXPORTED', at: transfer.file_exported_at, by: null });
  if (transfer.paid_at) steps.push({ kind: 'PAID', at: transfer.paid_at, by: transfer.paid_by });
  if (transfer.cancelled_at) steps.push({ kind: 'CANCELLED', at: transfer.cancelled_at, by: transfer.cancelled_by });
  return steps.sort((a, b) => b.at.localeCompare(a.at));
}
