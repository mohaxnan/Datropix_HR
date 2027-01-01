import { http, HttpResponse } from 'msw';
import type { Loan, LoanInput, LoanKind, LoanPayoutWay, LoanType, LoanTypeInput, LoanTypePatch, LoanTypeRef } from '@/modules/loans/loanTypes';
import type { LoansDb } from './loansHandlers';

/** The type with what one legal entity states of it in the place of the company's. */
export function ofEntity(db: LoansDb, type: MockLoanType, entity: string): MockLoanType {
  const own = db.entities.types.get(`${type.names.id} ${entity}`);
  return {
    ...type,
    ...(own && own.stopped !== null ? { stopped_at: own.stopped ? (type.stopped_at ?? '2027-01-01T07:00:00Z') : null } : {}),
    ...(own?.payout ?? {}),
  };
}

/** The company's types of loan in the loans mock, as backend `loans::types` (T-0279 S4). */

export interface MockLoanType extends Pick<LoanType, 'kind' | 'ready' | 'description' | 'stopped_at' | 'payout_ways' | 'default_payout' | 'version'> {
  /** Its id and its names of today: the loans of the type hold this same object. */
  names: LoanTypeRef;
}
export type LoanTypesMock = MockLoanType[];

const WAYS: readonly LoanPayoutWay[] = ['IN_RUN', 'OUTSIDE'];
const typeId = (n: number) => `a7000000-0000-4000-8000-${n.toString(16).padStart(12, '0')}`;
const made = (n: number, kind: LoanKind, name_ar: string, name_en: string, more: Partial<MockLoanType> = {}): MockLoanType => ({
  names: { id: typeId(n), name_ar, name_en },
  kind,
  ready: false,
  description: null,
  stopped_at: null,
  payout_ways: ['IN_RUN'],
  default_payout: 'IN_RUN',
  version: 1,
  ...more,
});

export const createLoanTypes = (): LoanTypesMock => {
  const ready = { ready: true, payout_ways: ['OUTSIDE'], default_payout: 'OUTSIDE' } satisfies Partial<MockLoanType>;
  return [made(1, 'LOAN', 'سلفة', 'Loan', { ...ready }), made(2, 'ADVANCE', 'سلفة على الراتب', 'Salary advance', { ...ready })];
};

/** For the demo: two types of the company, one of them off; `loan` is of the first. */
export function seedLoanTypes(db: LoansDb, loan: Loan | null): void {
  const car = made(3, 'LOAN', 'سلفة السيارة', 'Car loan', { description: 'لشراء سيارة، بعد موافقة المدير المالي.', payout_ways: ['IN_RUN', 'OUTSIDE'], default_payout: 'OUTSIDE' });
  db.types.push(car, made(4, 'LOAN', 'سلفة الزواج', 'Marriage loan', { stopped_at: '2026-12-01T07:00:00Z' }));
  if (loan) loan.loan_type = car.names;
}

/** The type a request is for; without `loan_type_id` the ready one of its kind. */
export const chosenType = (db: LoansDb, input: Pick<LoanInput, 'kind' | 'loan_type_id'>) =>
  db.types.find((type) => (input.loan_type_id ? type.names.id === input.loan_type_id : type.ready && type.kind === input.kind));

/** The ways of a loan: those its type allows now, and its own. */
export const waysOf = (db: LoansDb, loan: Loan): LoanPayoutWay[] => {
  const allowed = db.types.find(({ names }) => names.id === loan.loan_type?.id)?.payout_ways ?? [];
  return WAYS.filter((way) => allowed.includes(way) || way === (loan.payout_way ?? 'OUTSIDE'));
};

export function refused(status: 400 | 404 | 409, ...details: Array<{ field: string; code: string }>) {
  const code = { 400: 'VALIDATION_FAILED', 404: 'NOT_FOUND', 409: 'CONFLICT' }[status];
  return HttpResponse.json({ error: { code, message: 'mock', request_id: 'mock-request', details } }, { status });
}

const clean = (name: string) => name.trim().replace(/\s+/g, ' ');

export function view(db: LoansDb, company: MockLoanType, entity?: string): LoanType {
  const { names, ...type } = entity ? ofEntity(db, company, entity) : company;
  const own = entity ? db.entities.types.get(`${names.id} ${entity}`) : undefined;
  return {
    ...names,
    ...type,
    offered: type.stopped_at === null && (type.kind === 'LOAN' || db.advanceEnabled),
    loan_count: db.loans.filter((loan) => loan.loan_type?.id === names.id).length,
    ...(entity ? { of_entity: { legal_entity_id: entity, switch_inherited: (own?.stopped ?? null) === null, payout_inherited: !own?.payout, version: own?.version ?? 0 } } : {}),
  };
}

type Wanted = Pick<LoanType, 'name_ar' | 'name_en' | 'description' | 'payout_ways' | 'default_payout'>;

/** What is stored, or why it is refused. */
function checked(db: LoansDb, asked: Omit<Wanted, 'default_payout'> & { default_payout?: LoanPayoutWay | null }, own?: MockLoanType): Wanted | Response {
  const [name_ar, name_en, description] = [clean(asked.name_ar), clean(asked.name_en), asked.description?.trim() || null];
  const problems = Object.entries({ name_ar, name_en }).flatMap(([field, name]) => {
    const code = !name ? 'REQUIRED' : [...name].length > 100 ? 'TOO_LONG' : /[\p{L}\p{N}]/u.test(name) ? null : 'INVALID_VALUE';
    return code ? [{ field, code }] : [];
  });
  if (description && [...description].length > 500) problems.push({ field: 'description', code: 'TOO_LONG' });
  const payout_ways = WAYS.filter((way) => asked.payout_ways.includes(way));
  const default_payout = asked.default_payout ?? payout_ways[0];
  if (!default_payout || payout_ways.length === 0) problems.push({ field: 'payout_ways', code: 'REQUIRED' });
  else if (!payout_ways.includes(default_payout)) problems.push({ field: 'default_payout', code: 'NOT_ALLOWED' });
  if (problems.length > 0) return refused(400, ...problems);
  const taken = (['name_ar', 'name_en'] as const).filter((field) => {
    const name = { name_ar, name_en }[field];
    return name !== own?.names[field] && db.types.some((other) => other !== own && other.names[field].toLowerCase() === name.toLowerCase());
  });
  if (taken.length > 0) return refused(409, ...taken.map((field) => ({ field, code: 'NAME_TAKEN' })));
  return { name_ar, name_en, description, payout_ways, default_payout: default_payout! };
}

export function loanTypeHandlers(db: LoansDb) {
  const held = (id: unknown, version: number) => {
    const type = db.types.find(({ names }) => names.id === id);
    if (!type) return refused(404);
    return type.version === version ? type : refused(409, { field: 'expected_version', code: 'STALE_VERSION' });
  };
  return [
    http.get('*/v1/loan-types', ({ request }) => {
      const query = new URL(request.url).searchParams;
      const employee = query.get('employee_id');
      if (employee && query.get('legal_entity_id')) return refused(400, { field: 'employee_id', code: 'NOT_ALLOWED' });
      const entity = query.get('legal_entity_id') ?? db.people.employees.find(({ id }) => id === employee)?.legal_entity_id;
      const counted = (type: LoanType): LoanType => (db.entities.readsCompany ? type : { ...type, loan_count: null });
      return HttpResponse.json({ items: db.types.map((type) => counted(view(db, type, entity))), may_change: !entity || !db.entities.readOnly.has(entity) });
    }),
    http.post('*/v1/loan-types', async ({ request }) => {
      const input = (await request.json()) as LoanTypeInput;
      const wanted = checked(db, { ...input, description: input.description ?? null, payout_ways: input.payout_ways ?? ['IN_RUN'] });
      if (wanted instanceof Response) return wanted;
      const { name_ar, name_en, ...rest } = wanted;
      const type = made(0x1000 + ++db.seq, input.kind ?? 'LOAN', name_ar, name_en, rest);
      db.types.push(type);
      return HttpResponse.json(view(db, type), { status: 201 });
    }),
    http.patch('*/v1/loan-types/:id', async ({ params, request }) => {
      const patch = (await request.json()) as LoanTypePatch;
      const type = held(params.id, patch.expected_version);
      if (type instanceof Response) return type;
      const wanted = checked(
        db,
        {
          name_ar: patch.name_ar ?? type.names.name_ar,
          name_en: patch.name_en ?? type.names.name_en,
          description: patch.description ?? type.description,
          payout_ways: patch.payout_ways ?? type.payout_ways,
          default_payout: patch.default_payout ?? type.default_payout,
        },
        type,
      );
      if (wanted instanceof Response) return wanted;
      const { name_ar, name_en, ...rest } = wanted;
      Object.assign(type.names, { name_ar, name_en });
      const stopped_at = (patch.stopped ?? type.stopped_at !== null) ? (type.stopped_at ?? new Date().toISOString()) : null;
      Object.assign(type, rest, { stopped_at, version: type.version + 1 });
      return HttpResponse.json(view(db, type));
    }),
    http.delete('*/v1/loan-types/:id', ({ params, request }) => {
      const type = held(params.id, Number(new URL(request.url).searchParams.get('expected_version')));
      if (type instanceof Response) return type;
      if (type.ready) return refused(409, { field: 'loan_type_id', code: 'READY_TYPE' });
      if (view(db, type).loan_count) return refused(409, { field: 'loan_type_id', code: 'TYPE_USED' });
      db.types.splice(db.types.indexOf(type), 1);
      return new HttpResponse(null, { status: 204 });
    }),
  ];
}
