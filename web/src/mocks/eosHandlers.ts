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
  type SettlementInput,
} from '@/modules/eos/eosTypes';
import type { CustodyDb } from './custodyHandlers';
import { MOCK_LEGAL_ENTITIES } from './peopleData';
import { type LoansDb, createLoansDb, outstandingFor } from './loansHandlers';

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
 * CONFIRMATION_OUTDATED until it is recalculated). Synthetic data only.
 */

const T0 = '2026-12-01T07:00:00Z';
const pad = (n: number) => n.toString(16).padStart(12, '0');
const uuid = (prefix: string, n: number) => `${prefix}-0000-4000-8000-${pad(n)}`;

export interface EosDb {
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
  seq: number;
}

export function createEosDb({ loans = createLoansDb(), custody = null }: { loans?: LoansDb; custody?: CustodyDb | null } = {}): EosDb {
  return { loans, custody, settlements: [], resolutions: new Map(), frozen: new Map(), fromExitCase: new Set(), outdatedConfirmation: new Set(), seq: 0 };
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
  const toDraft = { status: 'DRAFT', submitted_at: null, approval_request_id: null };
  const now = outstandingCustody(db, settlement.employee_id).map((item) => item.id);
  const frozen = db.frozen.get(id) ?? [];
  const changed = now.length !== frozen.length || now.some((item) => !frozen.includes(item));
  if (outcome === 'APPROVED' && changed) Object.assign(settlement, toDraft, { warnings: [...settlement.warnings, 'CUSTODY_CHANGED'] });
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

function compute(db: EosDb, input: Pick<SettlementInput, 'employee_id' | 'termination_type' | 'last_working_day'>, settlementId?: string) {
  const { index, employee } = employeeOf(db, input.employee_id);
  if (!employee) throw new Invalid([{ field: 'employee_id', code: 'NOT_FOUND' }]);
  if (!ALL_TERMINATION_TYPES.includes(input.termination_type)) throw new Invalid([{ field: 'termination_type', code: 'INVALID_VALUE' }]);
  if (!/^\d{4}-\d{2}-\d{2}$/.test(input.last_working_day ?? '')) throw new Invalid([{ field: 'last_working_day', code: 'INVALID_FORMAT' }]);
  if (input.last_working_day < employee.hire_date) throw new Invalid([{ field: 'last_working_day', code: 'BEFORE_HIRE_DATE' }]);
  const contracts = db.loans.people.contracts.get(employee.id) ?? [];
  const contract = contracts[contracts.length - 1];
  const result = calculateSettlement({
    termination_type: input.termination_type,
    hire_date: employee.hire_date,
    last_working_day: input.last_working_day,
    wage: contract
      ? { basic: contract.basic_salary, housing: contract.housing_allowance, other: contract.other_allowances }
      : { basic: 0, housing: 0, other: 0 },
    leave_days_x100: 500 + (index % 5) * 350,
    loan_outstanding: outstandingFor(db.loans, employee.id),
  });
  if (!contract) result.warnings.unshift('NO_CONTRACT');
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
  const net = result.net_amount - deduction;
  const open = custody.some((item) => item.charge === null);
  const warnings = result.warnings.filter((warning) => warning !== 'NET_NEGATIVE');
  if (net < 0) warnings.push('NET_NEGATIVE');
  if (open) warnings.push(resolution.reason ? 'CUSTODY_WAIVED' : 'CUSTODY_OUTSTANDING');
  // Information only (T-0163, spec 13 §7): the loan balance the settlement does not cover.
  const uncovered = Math.min(result.loan_deduction, Math.max(0, -net));
  return {
    ...result,
    loan_covered: result.loan_deduction - uncovered,
    loan_uncovered: uncovered,
    net_amount: net,
    warnings,
    custody,
    custody_deduction: deduction,
    custody_override_reason: open ? resolution.reason : null,
  };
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
    rules_effective_from: '2005-01-01',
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
        settlement,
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
      return settlement ? HttpResponse.json(settlement) : error(404, 'NOT_FOUND');
    }),
    http.post('*/v1/eos/settlements/:id/recalculate', async ({ params, request }) => {
      const settlement = find(String(params.id));
      if (!settlement) return error(404, 'NOT_FOUND');
      if (settlement.status !== 'DRAFT') return notDraft();
      const input = ((await request.json().catch(() => ({}))) ?? {}) as RecalculateInput;
      if (db.fromExitCase.has(settlement.id)) {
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
    http.post('*/v1/eos/settlements/:id/submit', ({ params }) => {
      const settlement = find(String(params.id));
      if (!settlement) return error(404, 'NOT_FOUND');
      if (settlement.status !== 'DRAFT') return notDraft();
      Object.assign(settlement, compute(db, settlement, settlement.id));
      if (settlement.warnings.includes('CUSTODY_OUTSTANDING')) return error(409, 'CONFLICT', [{ field: 'custody', code: 'CUSTODY_OUTSTANDING' }]);
      if (db.outdatedConfirmation.has(settlement.id)) return error(409, 'CONFLICT', [{ field: 'exit_lines', code: 'CONFIRMATION_OUTDATED' }]);
      db.frozen.set(settlement.id, outstandingCustody(db, settlement.employee_id).map((item) => item.id));
      Object.assign(settlement, { status: 'PENDING_APPROVAL', submitted_at: new Date().toISOString(), approval_request_id: uuid('b1000000', ++db.seq) });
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
