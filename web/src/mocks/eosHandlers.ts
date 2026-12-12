import { http, HttpResponse, type RequestHandler } from 'msw';
import { calculateSettlement } from '@/modules/eos/eosModel';
import {
  TERMINATION_TYPES,
  type RecalculateInput,
  type Settlement,
  type SettlementDocument,
  type SettlementInput,
} from '@/modules/eos/eosTypes';
import { MOCK_LEGAL_ENTITIES } from './peopleData';
import { type LoansDb, createLoansDb, outstandingFor } from './loansHandlers';

/**
 * MSW handlers for `/v1/eos/*` (paths and shapes of the T-0122 backend `routes/eos.rs` +
 * `crates/eos/src/settlements.rs`): settlements DRAFT → PENDING_APPROVAL → CONFIRMED (or CANCELLED),
 * recalculate (optionally new terms), the document data. Numbers from `calculateSettlement` (the
 * backend's default rules); wage = latest contract, leave = a synthetic balance, loans = the loans
 * mock. `decideSettlement` stands in for the approvals engine. Synthetic data only.
 */

const T0 = '2026-12-01T07:00:00Z';
const pad = (n: number) => n.toString(16).padStart(12, '0');
const uuid = (prefix: string, n: number) => `${prefix}-0000-4000-8000-${pad(n)}`;

export interface EosDb {
  loans: LoansDb;
  settlements: Settlement[];
  seq: number;
}

export function createEosDb({ loans = createLoansDb() }: { loans?: LoansDb } = {}): EosDb {
  return { loans, settlements: [], seq: 0 };
}

/** The approvals decision: approved → CONFIRMED; rejected → back to DRAFT (like the backend job). */
export function decideSettlement(db: EosDb, id: string, outcome: 'APPROVED' | 'REJECTED'): void {
  const settlement = db.settlements.find((candidate) => candidate.id === id);
  if (settlement?.status !== 'PENDING_APPROVAL') return;
  if (outcome === 'APPROVED') Object.assign(settlement, { status: 'CONFIRMED', confirmed_at: T0 });
  else Object.assign(settlement, { status: 'DRAFT', submitted_at: null, approval_request_id: null });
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

function compute(db: EosDb, input: Pick<SettlementInput, 'employee_id' | 'termination_type' | 'last_working_day'>) {
  const { index, employee } = employeeOf(db, input.employee_id);
  if (!employee) throw new Invalid([{ field: 'employee_id', code: 'NOT_FOUND' }]);
  if (!TERMINATION_TYPES.includes(input.termination_type)) throw new Invalid([{ field: 'termination_type', code: 'INVALID_VALUE' }]);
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
  return result;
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
      return guard(() => {
        const terms = {
          employee_id: settlement.employee_id,
          termination_type: input.termination_type ?? settlement.termination_type,
          last_working_day: input.last_working_day ?? settlement.last_working_day,
        };
        Object.assign(settlement, terms, compute(db, terms), { calculated_at: new Date().toISOString() });
        return HttpResponse.json(settlement);
      });
    }),
    http.post('*/v1/eos/settlements/:id/submit', ({ params }) => {
      const settlement = find(String(params.id));
      if (!settlement) return error(404, 'NOT_FOUND');
      if (settlement.status !== 'DRAFT') return notDraft();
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
