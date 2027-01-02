import { http, HttpResponse, type RequestHandler } from 'msw';
import { calculateSettlement } from '@/modules/eos/eosModel';
import {
  ALL_TERMINATION_TYPES,
  type CustodyCharge,
  type CustodyItem,
  type RecalculateInput,
  type Settlement,
  type SettlementCustodyInput,
  type SettlementDocument,
  type SettlementExit,
  type SettlementExitLinesInput,
  type SettlementInput,
  type SettlementPaymentInput,
  type SettlementPaymentReversalInput,
  type SettlementWagePart,
} from '@/modules/eos/eosTypes';
import type { CustodyDb } from './custodyHandlers';
import { MOCK_LEGAL_ENTITIES } from './peopleData';
import { type LoansDb, createLoansDb, outstandingFor } from './loansHandlers';
import { leaves, onUnpaidPayslip } from './loansRules';
import { MOCK_ME } from './approvalsHandlers';

/**
 * MSW handlers for `/v1/eos/*` (paths and shapes of the T-0122 backend `routes/eos.rs` +
 * `crates/eos/src/settlements.rs`): settlements DRAFT → PENDING_APPROVAL → CONFIRMED (or CANCELLED),
 * recalculate (optionally new terms), the document data. Numbers from `calculateSettlement` (the
 * backend's default rules); wage = latest contract, leave = a synthetic balance, loans = the loans
 * mock. `decideSettlement` stands in for the approvals engine. Custody (T-0125): the OPEN assignments
 * of the custody mock are the un-returned items; PUT …/custody charges / waives them, submit refuses
 * with 409 CUSTODY_OUTSTANDING, the decision sends the settlement back to DRAFT with CUSTODY_CHANGED
 * when the items differ from those frozen at submit. The two refusals of a settlement made by an exit case (T-0152 S2
 * server) have no data of their own here: a test names the settlement in `fromExitCase` (recalculate with other
 * terms → 409 TERMS_FROM_EXIT_CASE on the changed field) or `outdatedConfirmation` (submit → 409 `exit_lines`
 * CONFIRMATION_OUTDATED until it is recalculated). `exits` gives a settlement the facts of its exit case: the notice
 * lines and the Art. 77 compensation follow, PUT …/exit-lines confirms them, and a confirmation holds only for the
 * amounts it was given for. `pay` gives an employee what he has beyond the amounts of his contract (T-0280 S4a): monthly
 * allowances, and under the code HOUSING what its formula gives. Synthetic data only.
 */

const T0 = '2026-12-01T07:00:00Z';
const pad = (n: number) => n.toString(16).padStart(12, '0');
const uuid = (prefix: string, n: number) => `${prefix}-0000-4000-8000-${pad(n)}`;

/** What the mock knows of an exit case; `compensation` = the Art. 77 line (amount, basis code, days). */
export interface MockExit {
  initiated_by: SettlementExit['initiated_by'];
  notice_owed_by: SettlementExit['notice_owed_by'];
  required: number;
  given: number;
  compensation?: { amount: number; basis: string; days: number | null };
}

/** A monthly allowance of an employee, or (code HOUSING) what the formula gives for the housing of his contract. */
export type MockPay = Omit<SettlementWagePart, 'in_award' | 'in_leave'>;

interface ExitSaid {
  input: SettlementExitLinesInput;
  /** The amounts the confirmations were given for. */
  owed: number;
  pay: number;
  compensation: number;
}

export interface EosDb {
  /** The rules version in use: its first day, and what of it is below the legal minimum (T-0290). */
  rules: { from: string; below: NonNullable<Settlement['rules_below_law']> };
  loans: LoansDb;
  /** Where the un-returned custody comes from (none without it). */
  custody: CustodyDb | null;
  settlements: Settlement[];
  /** Custody resolution per settlement (charges + waiver reason), as the backend stores it. */
  resolutions: Map<string, { charges: CustodyCharge[]; reason: string | null }>;
  /** The un-returned assignment ids frozen at submit, per settlement. */
  frozen: Map<string, string[]>;
  /** Settlements that belong to an exit case: their last working day and reason are changed on the case only. */
  fromExitCase: Set<string>;
  /** Settlements whose amounts changed after HR confirmed them; a recalculation takes the settlement out. */
  outdatedConfirmation: Set<string>;
  /** The exit case of a settlement, and what HR said about its exit lines. */
  exits: Map<string, MockExit>;
  exitSaid: Map<string, ExitSaid>;
  /** By employee. */
  pay: Map<string, MockPay[]>;
  /** False: the company's rule leaves the other allowances of the contract out of the award; the built-in one counts them. */
  otherInAward: boolean;
  /** The company recorded its exemption from paying through a bank. */
  cashExempt: boolean;
  /** The employee record of the signed-in person: nobody records the payment of his own settlement. */
  me: string | null;
  /** What was stored under each idempotency key. */
  paymentKeys: Map<string, { record: string; content: string }>;
  seq: number;
}

export function createEosDb({ loans = createLoansDb(), custody = null }: { loans?: LoansDb; custody?: CustodyDb | null } = {}): EosDb {
  return { rules: { from: '2005-01-01', below: [] }, loans, custody, settlements: [], resolutions: new Map(), frozen: new Map(), fromExitCase: new Set(), outdatedConfirmation: new Set(), exits: new Map(), exitSaid: new Map(), pay: new Map(), otherInAward: true, cashExempt: false, me: null, paymentKeys: new Map(), seq: 0 };
}

/** The OPEN custody assignments of an employee, oldest first (`custody::clearance::outstanding_of`). */
function outstandingCustody(db: EosDb, employeeId: string) {
  return (db.custody?.assignments ?? [])
    .filter((item) => item.employee_id === employeeId && item.status === 'OPEN')
    .sort((a, b) => a.assigned_on.localeCompare(b.assigned_on));
}

/**
 * The approvals decision: approved → CONFIRMED; rejected → back to DRAFT (like the backend job).
 * Approved while the un-returned custody differs from the list frozen at submit → DRAFT + CUSTODY_CHANGED.
 */
export function decideSettlement(db: EosDb, id: string, outcome: 'APPROVED' | 'REJECTED'): void {
  const settlement = db.settlements.find((candidate) => candidate.id === id);
  if (settlement?.status !== 'PENDING_APPROVAL') return;
  // It keeps its last request, which says who refused it and why.
  const toDraft = { status: 'DRAFT' };
  const now = outstandingCustody(db, settlement.employee_id).map((item) => item.id);
  const frozen = db.frozen.get(id) ?? [];
  const changed = now.length !== frozen.length || now.some((item) => !frozen.includes(item));
  if (outcome === 'APPROVED' && changed) Object.assign(settlement, toDraft, { warnings: [...settlement.warnings, 'CUSTODY_CHANGED'] });
  else if (outcome === 'APPROVED' && wageChanged(db, settlement)) Object.assign(settlement, toDraft, { warnings: [...settlement.warnings, 'WAGE_CHANGED'] });
  else if (outcome === 'APPROVED') Object.assign(settlement, { status: 'CONFIRMED', confirmed_at: T0 });
  else Object.assign(settlement, toDraft);
}

function error(status: number, code: string, details: Array<{ field: string; code: string }> = []) {
  return HttpResponse.json({ error: { code, message: 'mock', request_id: 'mock-request', details } }, { status });
}

class Invalid extends Error {
  readonly details: Array<{ field: string; code: string }>;
  constructor(details: Array<{ field: string; code: string }>) {
    super('invalid');
    this.details = details;
  }
}

function employeeOf(db: EosDb, id: string) {
  const people = db.loans.people;
  const index = people.employees.findIndex((employee) => employee.id === id);
  return { index, employee: people.employees[index] };
}

const contractOf = (db: EosDb, employeeId: string) => db.loans.people.contracts.get(employeeId)?.at(-1);

/** What the last wage is made of (`eos::wage::LastWage::parts`), with the rules of the company: the leave leaves out nothing. */
function wageParts(db: EosDb, employeeId: string): SettlementWagePart[] {
  const contract = contractOf(db, employeeId);
  if (!contract) return [];
  const pay = db.pay.get(employeeId) ?? [];
  const housing = pay.find(({ code }) => code === 'HOUSING');
  const plain = (code: string, amount: number) => ({ code, name_ar: null, name_en: null, amount, entered: amount, in_award: code !== 'OTHER' || db.otherInAward, in_leave: true });
  return [
    plain('BASIC', contract.basic_salary),
    // Never less than the contract.
    { ...plain('HOUSING', contract.housing_allowance), amount: Math.max(contract.housing_allowance, housing?.amount ?? 0), ...(housing?.formula_stopped ? { formula_stopped: true } : {}) },
    plain('OTHER', contract.other_allowances),
    ...pay.filter((one) => one !== housing).map((one) => ({ ...one, in_award: true, in_leave: true })),
  ].filter(({ amount, entered, ...part }) => amount > 0 || entered > 0 || ('formula_stopped' in part && part.formula_stopped));
}

/** The wage of now is not the one it was calculated with. Once sent only an amount that was entered counts (`settlements::wage_changed`). */
function wageChanged(db: EosDb, settlement: Settlement): boolean {
  const now = wageParts(db, settlement.employee_id);
  const sent = settlement.status !== 'DRAFT';
  if (!contractOf(db, settlement.employee_id)) return sent || settlement.wage_base > 0;
  if (!settlement.wage_parts) return now.some((part) => part.formula_stopped) || now.reduce((sum, part) => sum + (part.in_award ? part.amount : 0), 0) !== settlement.wage_base;
  const key = (parts: SettlementWagePart[]) =>
    JSON.stringify(sent ? parts.filter(({ entered }) => entered > 0).map(({ code, entered }) => [code, entered]) : parts.map(({ code, amount, formula_stopped }) => [code, amount, formula_stopped === true]));
  return key(settlement.wage_parts) !== key(now);
}

/** One settlement as it is read: with WAGE_CHANGED while it is not confirmed. The list does not say it. */
function asRead(db: EosDb, settlement: Settlement): Settlement {
  const open = settlement.status === 'DRAFT' || settlement.status === 'PENDING_APPROVAL';
  return open && !settlement.warnings.includes('WAGE_CHANGED') && wageChanged(db, settlement) ? { ...settlement, warnings: [...settlement.warnings, 'WAGE_CHANGED'] } : settlement;
}

function compute(db: EosDb, input: Pick<SettlementInput, 'employee_id' | 'termination_type' | 'last_working_day'>, settlementId?: string) {
  const { index, employee } = employeeOf(db, input.employee_id);
  if (!employee) throw new Invalid([{ field: 'employee_id', code: 'NOT_FOUND' }]);
  if (!ALL_TERMINATION_TYPES.includes(input.termination_type)) throw new Invalid([{ field: 'termination_type', code: 'INVALID_VALUE' }]);
  if (!/^\d{4}-\d{2}-\d{2}$/.test(input.last_working_day ?? '')) throw new Invalid([{ field: 'last_working_day', code: 'INVALID_FORMAT' }]);
  if (input.last_working_day < employee.hire_date) throw new Invalid([{ field: 'last_working_day', code: 'BEFORE_HIRE_DATE' }]);
  const contract = contractOf(db, employee.id);
  const parts = wageParts(db, employee.id);
  const of = (code: string) => parts.find((part) => part.code === code)?.amount ?? 0;
  const wage = { basic: of('BASIC'), housing: of('HOUSING'), other: of('OTHER'), allowances: parts.reduce((sum, { code, amount }) => sum + (['BASIC', 'HOUSING', 'OTHER'].includes(code) ? 0 : amount), 0) };
  const result = calculateSettlement({
    termination_type: input.termination_type,
    hire_date: employee.hire_date,
    last_working_day: input.last_working_day,
    wage,
    leave_days_x100: 500 + (index % 5) * 350,
    loan_outstanding: outstandingFor(db.loans, employee.id),
    other_in_award: db.otherInAward,
  });
  if (!contract) result.warnings.unshift('NO_CONTRACT');
  if (db.rules.below.length > 0) result.warnings.unshift('RULES_BELOW_LAW');
  if (parts.some((part) => part.formula_stopped)) result.warnings.push('FORMULA_STOPPED');
  // Custody: charges of items returned since drop out; the rest is deducted; uncharged items need a waiver.
  const resolution = (settlementId ? db.resolutions.get(settlementId) : undefined) ?? { charges: [], reason: null };
  const custody: CustodyItem[] = outstandingCustody(db, employee.id).map((item) => ({
    assignment_id: item.id,
    asset_id: item.asset_id,
    asset_code: item.asset_code,
    category: item.category,
    assigned_on: item.assigned_on,
    book_value: item.value ?? 0,
    charge: resolution.charges.find((charge) => charge.assignment_id === item.id)?.amount ?? null,
  }));
  const deduction = custody.reduce((sum, item) => sum + (item.charge ?? 0), 0);
  if (deduction > 0) result.lines.push({ code: 'CUSTODY_CHARGE', kind: 'DEDUCTION', amount: deduction, quantity: null, unit: null, rate: null });
  const exit = exitLines(db, settlementId, input.last_working_day, wage.basic + wage.housing + wage.other + wage.allowances);
  result.lines.push(...exit.lines);
  const net = result.net_amount - deduction + exit.fields.notice_pay + exit.fields.compensation - exit.fields.notice_owed;
  const open = custody.some((item) => item.charge === null);
  const warnings = result.warnings.filter((warning) => warning !== 'NET_NEGATIVE');
  if (net < 0) warnings.push('NET_NEGATIVE');
  if (open) warnings.push(resolution.reason ? 'CUSTODY_WAIVED' : 'CUSTODY_OUTSTANDING');
  warnings.push(...exit.warnings);
  // A payslip that is not paid yet pays him a loan (T-0279 S5).
  if (onUnpaidPayslip(db.loans, employee.id)) warnings.push('LOAN_PAYOUT_IN_PAYROLL');
  // Information only (T-0163, spec 13 §7): the loan balance the settlement does not cover.
  const uncovered = Math.min(result.loan_deduction, Math.max(0, -net));
  return {
    ...result,
    ...exit.fields,
    rules_effective_from: db.rules.from,
    rules_below_law: db.rules.below.length > 0 ? db.rules.below : undefined,
    wage_parts: parts,
    loan_covered: result.loan_deduction - uncovered,
    loan_uncovered: uncovered,
    net_amount: net,
    warnings,
    custody,
    custody_deduction: deduction,
    custody_override_reason: open ? resolution.reason : null,
  };
}

/** The exit lines of a settlement as the server's `calculate` builds them from the case and what HR said. */
function exitLines(db: EosDb, id: string | undefined, lastDay: string, wage: number) {
  const facts = id ? db.exits.get(id) : undefined;
  const said = id ? db.exitSaid.get(id) : undefined;
  const missing = facts ? Math.max(0, facts.required - facts.given) : 0;
  const money = Math.round((wage * missing) / 30);
  const owed = facts?.notice_owed_by === 'EMPLOYEE' ? money : 0;
  const pay = facts?.notice_owed_by === 'EMPLOYER' ? money : 0;
  const typed = said?.input.contract_compensation ?? null;
  const law = facts?.compensation;
  const compensation = law ? (typed ?? law.amount) : 0;
  const deduct = Boolean(said?.input.deduct_notice_owed) && owed > 0 && said?.owed === owed;
  const bothLines = pay > 0 && compensation > 0;
  const both = Boolean(said?.input.confirm_notice_and_compensation) && bothLines && said?.pay === pay && said.compensation === compensation;
  const notice = { quantity: missing, unit: 'DAYS' as const, rate: '1/30', wage_base: wage };
  const lines: Settlement['lines'] = [];
  if (pay > 0) lines.push({ code: 'NOTICE_PAY', kind: 'EARNING', amount: pay, ...notice });
  if (law && typed !== null) lines.push({ code: 'ART_77_COMPENSATION', kind: 'EARNING', amount: typed, quantity: null, unit: null, rate: 'CONTRACT_AMOUNT' });
  else if (law) lines.push({ code: 'ART_77_COMPENSATION', kind: 'EARNING', amount: law.amount, quantity: law.days, unit: 'DAYS', rate: law.basis, wage_base: wage });
  if (deduct) lines.push({ code: 'NOTICE_OWED', kind: 'DEDUCTION', amount: owed, ...notice });
  const dueBy = new Date(Date.parse(`${lastDay}T00:00:00Z`) + (facts?.initiated_by === 'EMPLOYEE' ? 14 : 7) * 86_400_000).toISOString().slice(0, 10);
  const exit: SettlementExit | null = facts
    ? {
        exit_case_id: uuid('b2000000', 1),
        initiated_by: facts.initiated_by,
        notice_owed_by: facts.notice_owed_by,
        notice_required_days: facts.required,
        notice_given_days: facts.given,
        notice_shortfall_days: missing,
        released_by_consent: false,
        wage_base: wage,
        notice_owed_calculated: owed,
        due_by: dueBy,
      }
    : null;
  return {
    lines,
    warnings: [...(owed > 0 && !deduct ? ['NOTICE_OWED_NOT_DEDUCTED'] : []), ...(bothLines ? ['NOTICE_AND_COMPENSATION_BOTH'] : [])],
    fields: {
      notice_pay: pay,
      compensation,
      contract_compensation: typed,
      notice_owed: deduct ? owed : 0,
      notice_owed_confirmed: deduct,
      notice_and_compensation_confirmed: both,
      ...(exit ? { exit, due_by: dueBy } : {}),
    },
  };
}

/** Demo and tests: ties a settlement to an exit case and recalculates it. */
export function giveMockExit(db: EosDb, settlement: Settlement, exit: MockExit): void {
  db.exits.set(settlement.id, exit);
  Object.assign(settlement, compute(db, settlement, settlement.id));
}

/** A new DRAFT settlement with what `compute` worked out, kept in the db. */
function stored(db: EosDb, input: SettlementInput, calculated: ReturnType<typeof compute>): Settlement {
  const now = new Date().toISOString();
  const settlement: Settlement = {
    id: uuid('b0000000', ++db.seq),
    employee_id: input.employee_id,
    termination_type: input.termination_type,
    last_working_day: input.last_working_day,
    status: 'DRAFT',
    ...calculated,
    approval_request_id: null,
    note: input.note ?? null,
    calculated_at: now,
    submitted_at: null,
    confirmed_at: null,
    created_at: now,
  };
  db.settlements.push(settlement);
  return settlement;
}

/** Demo and tests: a DRAFT settlement as `POST /v1/eos/settlements` would save it (an exit case makes one, T-0258). */
export function addMockSettlement(db: EosDb, input: SettlementInput): Settlement {
  return stored(db, input, compute(db, input));
}

export function createEosHandlers(db: EosDb): RequestHandler[] {
  const find = (id: string) => db.settlements.find((settlement) => settlement.id === id);
  const guard = (run: () => Response) => {
    try {
      return run();
    } catch (failure) {
      if (failure instanceof Invalid) return error(422, 'VALIDATION_FAILED', failure.details);
      throw failure;
    }
  };
  const notDraft = () => error(409, 'CONFLICT', [{ field: 'status', code: 'NOT_DRAFT' }]);
  return [
    http.get('*/v1/eos/settlements', ({ request }) => {
      const query = new URL(request.url).searchParams;
      const status = query.get('status');
      const employee = query.get('employee_id');
      const items = [...db.settlements]
        .reverse()
        .filter((settlement) => (!status || settlement.status === status) && (!employee || settlement.employee_id === employee));
      return HttpResponse.json({ items, page: { has_more: false, next_cursor: null } });
    }),
    http.post('*/v1/eos/settlements', async ({ request }) => {
      const input = (await request.json()) as SettlementInput;
      return guard(() => {
        if ((input.note ?? '').length > 500) throw new Invalid([{ field: 'note', code: 'TOO_LONG' }]);
        const calculated = compute(db, input);
        if (db.settlements.some((s) => s.employee_id === input.employee_id && (s.status === 'DRAFT' || s.status === 'PENDING_APPROVAL'))) {
          return error(409, 'CONFLICT', [{ field: 'employee_id', code: 'OPEN_SETTLEMENT' }]);
        }
        const settlement = stored(db, input, calculated);
        return HttpResponse.json(settlement, { status: 201 });
      });
    }),
    http.get('*/v1/eos/settlements/:id/document', ({ params }) => {
      const settlement = find(String(params.id));
      if (!settlement) return error(404, 'NOT_FOUND');
      const { employee } = employeeOf(db, settlement.employee_id);
      const entity = MOCK_LEGAL_ENTITIES.find((candidate) => candidate.id === employee?.legal_entity_id) ?? MOCK_LEGAL_ENTITIES[0]!;
      const body: SettlementDocument = {
        settlement: asRead(db, settlement),
        employee: {
          employee_code: employee?.employee_code ?? '',
          full_name_ar: employee?.full_name_ar ?? '',
          full_name_en: employee?.full_name_en ?? '',
          hire_date: employee?.hire_date ?? '',
        },
        legal_entity: { name_ar: entity.name_ar, name_en: entity.name_en },
        is_draft: settlement.status !== 'CONFIRMED',
        generated_on: db.loans.today,
      };
      return HttpResponse.json(body);
    }),
    http.get('*/v1/eos/settlements/:id', ({ params }) => {
      const settlement = find(String(params.id));
      return settlement ? HttpResponse.json(asRead(db, settlement)) : error(404, 'NOT_FOUND');
    }),
    http.post('*/v1/eos/settlements/:id/recalculate', async ({ params, request }) => {
      const settlement = find(String(params.id));
      if (!settlement) return error(404, 'NOT_FOUND');
      if (settlement.status !== 'DRAFT') return notDraft();
      const input = ((await request.json().catch(() => ({}))) ?? {}) as RecalculateInput;
      if (db.fromExitCase.has(settlement.id) || db.exits.has(settlement.id)) {
        // The first changed term, the last working day before the reason, as the server answers.
        const changed = (['last_working_day', 'termination_type'] as const).find((field) => input[field] != null && input[field] !== settlement[field]);
        if (changed) return error(409, 'CONFLICT', [{ field: changed, code: 'TERMS_FROM_EXIT_CASE' }]);
      }
      return guard(() => {
        const terms = {
          employee_id: settlement.employee_id,
          termination_type: input.termination_type ?? settlement.termination_type,
          last_working_day: input.last_working_day ?? settlement.last_working_day,
        };
        Object.assign(settlement, terms, compute(db, terms, settlement.id), { calculated_at: new Date().toISOString() });
        db.outdatedConfirmation.delete(settlement.id);
        return HttpResponse.json(settlement);
      });
    }),
    http.put('*/v1/eos/settlements/:id/custody', async ({ params, request }) => {
      const settlement = find(String(params.id));
      if (!settlement) return error(404, 'NOT_FOUND');
      if (settlement.status !== 'DRAFT') return notDraft();
      const input = (await request.json()) as SettlementCustodyInput;
      const charges = input.charges ?? [];
      const reason = input.override_reason?.trim() || null;
      const details: Array<{ field: string; code: string }> = [];
      if (charges.length > 100) details.push({ field: 'charges', code: 'TOO_MANY' });
      charges.forEach((charge, i) => {
        if (charge.amount < 1 || charge.amount > 100_000_000_000) details.push({ field: `charges[${i}].amount`, code: 'OUT_OF_RANGE' });
        if (charges.slice(0, i).some((c) => c.assignment_id === charge.assignment_id)) details.push({ field: `charges[${i}].assignment_id`, code: 'DUPLICATE' });
      });
      if (reason && reason.length < 10) details.push({ field: 'override_reason', code: 'TOO_SHORT' });
      if (reason && reason.length > 1000) details.push({ field: 'override_reason', code: 'TOO_LONG' });
      if (details.length > 0) return error(400, 'VALIDATION_FAILED', details);
      const open = outstandingCustody(db, settlement.employee_id).map((item) => item.id);
      const stale = charges.flatMap((charge, i) =>
        open.includes(charge.assignment_id) ? [] : [{ field: `charges[${i}].assignment_id`, code: 'NOT_OUTSTANDING' }],
      );
      if (stale.length > 0) return error(409, 'CONFLICT', stale);
      db.resolutions.set(settlement.id, { charges, reason });
      Object.assign(settlement, compute(db, settlement, settlement.id), { calculated_at: new Date().toISOString() });
      return HttpResponse.json(settlement);
    }),
    http.put('*/v1/eos/settlements/:id/exit-lines', async ({ params, request }) => {
      const settlement = find(String(params.id));
      if (!settlement) return error(404, 'NOT_FOUND');
      const input = (await request.json()) as SettlementExitLinesInput;
      const typed = input.contract_compensation ?? null;
      if (typed !== null && (typed < 1 || typed > 100_000_000_000)) return error(400, 'VALIDATION_FAILED', [{ field: 'contract_compensation', code: 'OUT_OF_RANGE' }]);
      if (settlement.status !== 'DRAFT') return notDraft();
      if (typed !== null && settlement.termination_type !== 'ART_77_UNLAWFUL') return error(400, 'VALIDATION_FAILED', [{ field: 'contract_compensation', code: 'NOT_FOR_TYPE' }]);
      const before = db.exitSaid.get(settlement.id);
      // The confirmations are given for the amounts of this answer.
      db.exitSaid.set(settlement.id, { input, owed: 0, pay: 0, compensation: 0 });
      const fresh = compute(db, settlement, settlement.id);
      const owed = fresh.exit?.notice_owed_calculated ?? 0;
      const details: Array<{ field: string; code: string }> = [];
      if (input.deduct_notice_owed && owed === 0) details.push({ field: 'deduct_notice_owed', code: 'NOTHING_OWED' });
      if (input.confirm_notice_and_compensation && !(fresh.notice_pay > 0 && fresh.compensation > 0)) details.push({ field: 'confirm_notice_and_compensation', code: 'NOT_BOTH_LINES' });
      if (details.length > 0) {
        if (before) db.exitSaid.set(settlement.id, before);
        else db.exitSaid.delete(settlement.id);
        return error(400, 'VALIDATION_FAILED', details);
      }
      db.exitSaid.set(settlement.id, { input, owed, pay: fresh.notice_pay, compensation: fresh.compensation });
      Object.assign(settlement, compute(db, settlement, settlement.id), { calculated_at: new Date().toISOString() });
      return HttpResponse.json(settlement);
    }),
    http.post('*/v1/eos/settlements/:id/submit', ({ params }) => {
      const settlement = find(String(params.id));
      if (!settlement) return error(404, 'NOT_FOUND');
      if (settlement.status !== 'DRAFT') return notDraft();
      const fresh = compute(db, settlement, settlement.id);
      // As on the server: a refusal about the exit lines stores nothing of the recalculation.
      const takenBack =
        (settlement.notice_owed_confirmed && !fresh.notice_owed_confirmed) || (settlement.notice_and_compensation_confirmed && !fresh.notice_and_compensation_confirmed);
      if (!fresh.warnings.includes('CUSTODY_OUTSTANDING')) {
        const wage = ['NO_CONTRACT', 'FORMULA_STOPPED'].find((code) => fresh.warnings.includes(code));
        if (wage) return error(409, 'CONFLICT', [{ field: 'wage', code: wage }]);
        if (fresh.warnings.includes('RULES_BELOW_LAW')) return error(409, 'CONFLICT', [{ field: 'rules', code: 'RULES_BELOW_LAW' }]);
        if (takenBack) return error(409, 'CONFLICT', [{ field: 'exit_lines', code: 'CONFIRMATION_OUTDATED' }]);
        if (fresh.warnings.includes('NOTICE_AND_COMPENSATION_BOTH') && !fresh.notice_and_compensation_confirmed) {
          return error(409, 'CONFLICT', [{ field: 'exit_lines', code: 'NOTICE_AND_COMPENSATION_BOTH' }]);
        }
      }
      Object.assign(settlement, fresh);
      if (settlement.warnings.includes('CUSTODY_OUTSTANDING')) return error(409, 'CONFLICT', [{ field: 'custody', code: 'CUSTODY_OUTSTANDING' }]);
      leaves(db.loans, settlement.employee_id);
      if (onUnpaidPayslip(db.loans, settlement.employee_id)) return error(409, 'CONFLICT', [{ field: 'loans', code: 'LOAN_PAYOUT_IN_PAYROLL' }]);
      if (db.outdatedConfirmation.has(settlement.id)) return error(409, 'CONFLICT', [{ field: 'exit_lines', code: 'CONFIRMATION_OUTDATED' }]);
      db.frozen.set(settlement.id, outstandingCustody(db, settlement.employee_id).map((item) => item.id));
      settlement.warnings = settlement.warnings.filter((code) => code !== 'LOAN_PAYOUT_IN_PAYROLL');
      Object.assign(settlement, { status: 'PENDING_APPROVAL', submitted_at: new Date().toISOString(), approval_request_id: uuid('b1000000', ++db.seq) });
      return HttpResponse.json(settlement);
    }),
    http.post('*/v1/eos/settlements/:id/payment', async ({ params, request }) => {
      const settlement = find(String(params.id));
      const { idempotency_key: key, ...input } = (await request.json()) as SettlementPaymentInput;
      const details: Array<{ field: string; code: string }> = [];
      const why = input.method_reason?.trim() || null;
      const reference = input.reference?.trim() || null;
      if (input.paid_on > db.loans.today) details.push({ field: 'paid_on', code: 'FUTURE_DATE' });
      if (!reference && input.method !== 'CASH') details.push({ field: 'reference', code: 'REFERENCE_REQUIRED' });
      if (why && input.method === 'BANK_TRANSFER') details.push({ field: 'method_reason', code: 'NOT_ALLOWED' });
      if (!why && input.method !== 'BANK_TRANSFER') details.push({ field: 'method_reason', code: 'METHOD_REASON_REQUIRED' });
      if (details.length > 0) return error(400, 'VALIDATION_FAILED', details);
      if (!settlement) return error(404, 'NOT_FOUND');
      const content = JSON.stringify([settlement.id, input.paid_on, input.method, reference, why, input.payee_note?.trim() || null]);
      const known = db.paymentKeys.get(key);
      if (known) {
        const live = settlement.payment?.id === known.record && known.content === content;
        return live ? HttpResponse.json(settlement) : error(409, 'CONFLICT', [{ field: 'idempotency_key', code: 'KEY_REUSED' }]);
      }
      if (db.me === settlement.employee_id) return error(400, 'VALIDATION_FAILED', [{ field: 'settlement_id', code: 'OWN_SETTLEMENT' }]);
      if (settlement.status !== 'CONFIRMED') return error(409, 'CONFLICT', [{ field: 'status', code: 'NOT_CONFIRMED' }]);
      if (settlement.payment) return error(409, 'CONFLICT', [{ field: 'payment', code: 'ALREADY_PAID' }]);
      if (settlement.net_amount <= 0) return error(409, 'CONFLICT', [{ field: 'net_amount', code: 'NOTHING_TO_PAY' }]);
      if (input.method === 'CHEQUE') return error(400, 'VALIDATION_FAILED', [{ field: 'method', code: 'NOT_OFFERED' }]);
      if (input.method === 'CASH' && !db.cashExempt) return error(400, 'VALIDATION_FAILED', [{ field: 'method', code: 'CASH_NOT_EXEMPT' }]);
      const id = uuid('b3000000', ++db.seq);
      settlement.payment = {
        id,
        amount: settlement.net_amount,
        paid_on: input.paid_on,
        method: input.method,
        reference,
        method_reason: why,
        payee_note: input.payee_note?.trim() || null,
        recorded_by_membership_id: MOCK_ME,
        recorded_at: new Date().toISOString(),
      };
      if (input.paid_on < settlement.last_working_day) settlement.warnings = [...settlement.warnings, 'PAID_BEFORE_LAST_DAY'];
      db.paymentKeys.set(key, { record: id, content });
      return HttpResponse.json(settlement);
    }),
    http.post('*/v1/eos/settlements/:id/payment/reversal', async ({ params, request }) => {
      const settlement = find(String(params.id));
      const input = (await request.json()) as SettlementPaymentReversalInput;
      const reason = input.reason.trim();
      if (reason.length < 10 || reason.length > 300) return error(400, 'VALIDATION_FAILED', [{ field: 'reason', code: reason ? 'LENGTH' : 'REQUIRED' }]);
      if (!settlement) return error(404, 'NOT_FOUND');
      const content = JSON.stringify([input.payment_id, reason]);
      const known = db.paymentKeys.get(input.idempotency_key);
      if (known) return known.content === content ? HttpResponse.json(settlement) : error(409, 'CONFLICT', [{ field: 'idempotency_key', code: 'KEY_REUSED' }]);
      if (db.me === settlement.employee_id) return error(400, 'VALIDATION_FAILED', [{ field: 'settlement_id', code: 'OWN_SETTLEMENT' }]);
      const reversals = settlement.payment_reversals ?? [];
      if (reversals.some(({ payment }) => payment.id === input.payment_id)) return error(409, 'CONFLICT', [{ field: 'payment_id', code: 'ALREADY_REVERSED' }]);
      const payment = settlement.payment;
      if (payment?.id !== input.payment_id) return error(400, 'VALIDATION_FAILED', [{ field: 'payment_id', code: 'NOT_FOUND' }]);
      const id = uuid('b4000000', ++db.seq);
      settlement.payment_reversals = [...reversals, { id, payment: payment!, reason, reversed_by_membership_id: MOCK_ME, reversed_at: new Date().toISOString() }];
      settlement.payment = null;
      settlement.warnings = settlement.warnings.filter((code) => code !== 'PAID_BEFORE_LAST_DAY');
      db.paymentKeys.set(input.idempotency_key, { record: id, content });
      return HttpResponse.json(settlement);
    }),
    http.post('*/v1/eos/settlements/:id/cancel', ({ params }) => {
      const settlement = find(String(params.id));
      if (!settlement) return error(404, 'NOT_FOUND');
      if (settlement.status !== 'DRAFT') return notDraft();
      settlement.status = 'CANCELLED';
      return HttpResponse.json(settlement);
    }),
  ];
}
