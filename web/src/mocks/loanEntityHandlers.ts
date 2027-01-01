import { http, HttpResponse } from 'msw';
import type { LoanEntityPolicyInput, LoanPayoutWay, LoanScopePolicy, LoanTypeEntityInput } from '@/modules/loans/loanTypes';
import { refused, view } from './loanTypeHandlers';
import type { LoansDb } from './loansHandlers';
import { MOCK_LEGAL_ENTITIES } from './peopleData';

/** The loan settings of each legal entity, as backend `loans::entity_policy` and `loans::types` (T-0280 S4c). */

type Values = Pick<LoanScopePolicy, 'max_wage_multiple' | 'wage_basis' | 'one_active'>;
type Stated = { [Field in keyof Values]: Values[Field] | null };

export interface LoanEntitiesMock {
  /** The legal entities of the company. */
  ids: string[];
  /** False: the reader looks after some of them only. */
  readsCompany: boolean;
  /** Those he may read and not change. */
  readOnly: Set<string>;
  /** The three settings of the company; the settings mock keeps them up to date. */
  company: Values;
  policies: Map<string, Stated & { version: number }>;
  /** By type and entity. */
  types: Map<string, { stopped: boolean | null; payout: { payout_ways: LoanPayoutWay[]; default_payout: LoanPayoutWay } | null; version: number }>;
}

/** A company with one legal entity. */
export const createLoanEntities = (): LoanEntitiesMock => ({
  ids: [MOCK_LEGAL_ENTITIES[0]!.id],
  readsCompany: true,
  readOnly: new Set(),
  company: { max_wage_multiple: 0, wage_basis: 'FULL_WAGE', one_active: false },
  policies: new Map(),
  types: new Map(),
});

/** For the demo: a second legal entity, which allows fewer wages and has a type off. */
export function seedLoanEntities(db: LoansDb): void {
  const [, second] = MOCK_LEGAL_ENTITIES;
  db.entities.ids = MOCK_LEGAL_ENTITIES.map(({ id }) => id);
  db.entities.policies.set(second!.id, { max_wage_multiple: 2, wage_basis: 'BASIC_WAGE', one_active: null, version: 1 });
  const car = db.types.find(({ ready }) => !ready);
  if (car) db.entities.types.set(`${car.names.id} ${second!.id}`, { stopped: true, payout: null, version: 1 });
}

function policyOf({ entities }: LoansDb, id: string | null): LoanScopePolicy {
  const own = id ? entities.policies.get(id) : undefined;
  const inherited = (field: keyof Values) => id !== null && (own?.[field] ?? null) === null;
  return {
    legal_entity_id: id,
    max_wage_multiple: own?.max_wage_multiple ?? entities.company.max_wage_multiple,
    max_wage_multiple_inherited: inherited('max_wage_multiple'),
    wage_basis: own?.wage_basis ?? entities.company.wage_basis,
    wage_basis_inherited: inherited('wage_basis'),
    one_active: own?.one_active ?? entities.company.one_active,
    one_active_inherited: inherited('one_active'),
    version: id ? (own?.version ?? 0) : null,
    may_change: id === null || !entities.readOnly.has(id),
  };
}

const WAYS: readonly LoanPayoutWay[] = ['IN_RUN', 'OUTSIDE'];
const stale = () => refused(409, { field: 'expected_version', code: 'STALE_VERSION' });

export function loanEntityHandlers(db: LoansDb) {
  const { entities } = db;
  const isEdited = (id: string) => {
    const own = entities.policies.get(id);
    const typed = [...entities.types].some(([key, type]) => key.endsWith(` ${id}`) && (type.stopped !== null || type.payout !== null));
    return typed || [own?.max_wage_multiple, own?.wage_basis, own?.one_active].some((value) => value != null);
  };
  return [
    http.get('*/v1/loan-policy/legal-entities', () =>
      HttpResponse.json({
        items: MOCK_LEGAL_ENTITIES.filter(({ id }) => entities.ids.includes(id)).map(({ id, name_ar, name_en }) => ({ id, name_ar, name_en, edited: isEdited(id), may_change: !entities.readOnly.has(id) })),
        reads_company: entities.readsCompany,
      }),
    ),
    http.get('*/v1/loan-policy', ({ request }) => HttpResponse.json(policyOf(db, new URL(request.url).searchParams.get('legal_entity_id')))),
    http.put('*/v1/loan-policy/legal-entities/:entity', async ({ params, request }) => {
      const id = String(params.entity);
      const input = (await request.json()) as LoanEntityPolicyInput;
      if (!entities.ids.includes(id)) return refused(404);
      if (input.max_wage_multiple != null && !(input.max_wage_multiple >= 1 && input.max_wage_multiple <= 25)) return refused(400, { field: 'max_wage_multiple', code: 'OUT_OF_RANGE' });
      const version = entities.policies.get(id)?.version ?? 0;
      if (version !== input.expected_version) return stale();
      entities.policies.set(id, { max_wage_multiple: input.max_wage_multiple ?? null, wage_basis: input.wage_basis ?? null, one_active: input.one_active ?? null, version: version + 1 });
      return HttpResponse.json(policyOf(db, id));
    }),
    http.put('*/v1/loan-types/:type/legal-entities/:entity', async ({ params, request }) => {
      const id = String(params.entity);
      const input = (await request.json()) as LoanTypeEntityInput;
      const type = db.types.find(({ names }) => names.id === params.type);
      if (!type || !entities.ids.includes(id)) return refused(404);
      const ways = input.payout_ways;
      if (ways?.length === 0) return refused(400, { field: 'payout_ways', code: 'REQUIRED' });
      if (input.default_payout && !ways?.includes(input.default_payout)) return refused(400, { field: 'default_payout', code: 'NOT_ALLOWED' });
      const key = `${type.names.id} ${id}`;
      const version = entities.types.get(key)?.version ?? 0;
      if (version !== input.expected_version) return stale();
      const sorted = WAYS.filter((way) => ways?.includes(way));
      entities.types.set(key, { stopped: input.stopped ?? null, payout: ways ? { payout_ways: sorted, default_payout: input.default_payout ?? sorted[0]! } : null, version: version + 1 });
      return HttpResponse.json({ ...view(db, type, id), ...(entities.readsCompany ? {} : { loan_count: null }) });
    }),
  ];
}
