import { http, HttpResponse } from 'msw';
import { isNationalityCode } from '@/modules/people/nationalities';
import type { TicketCostInput, TicketPolicy, TicketPolicyInput } from '@/modules/payroll/payrollTypes';

/** The ticket policy of the mock company (T-0282), with the rules of `payroll::ticket_policy`. */
export interface TicketsMock {
  policy: Omit<TicketPolicy, 'costs'>;
  amounts: Map<string, number>;
}
export const createTicketsMock = (): TicketsMock => ({ policy: { version: 0, pays: null, includes_family: false, max_family_members: 0, may_change: true }, amounts: new Map() });

const refused = (status: number, detail?: { field: string; code: string }) =>
  HttpResponse.json({ error: { code: status === 404 ? 'NOT_FOUND' : status === 409 ? 'CONFLICT' : 'VALIDATION_FAILED', message: 'mock', request_id: 'mock', details: detail ? [detail] : [] } }, { status });
const STALE = { field: 'expected_version', code: 'STALE_VERSION' };

export function ticketPolicyHandlers(db: TicketsMock, people: () => ReadonlyArray<{ nationality: string; status: string }>) {
  function answer(): TicketPolicy {
    const counts = new Map<string, number>();
    for (const { nationality, status } of people()) if (status === 'ACTIVE') counts.set(nationality, (counts.get(nationality) ?? 0) + 1);
    const costs = [...new Set([...counts.keys(), ...db.amounts.keys()])].sort().map((nationality) => ({ nationality, employee_count: counts.get(nationality) ?? 0, amount: db.amounts.get(nationality) ?? null }));
    return { ...db.policy, costs: costs.toSorted((a, b) => b.employee_count - a.employee_count) };
  }
  return [
    http.get('*/v1/payroll/ticket-policy', () => HttpResponse.json(answer())),
    http.put('*/v1/payroll/ticket-policy', async ({ request }) => {
      const input = (await request.json()) as TicketPolicyInput;
      const { pays, includes_family } = input;
      if (includes_family && (input.max_family_members < 1 || input.max_family_members > 10)) return refused(400, { field: 'max_family_members', code: 'OUT_OF_RANGE' });
      if (input.expected_version !== db.policy.version) return refused(409, STALE);
      const next = { pays, includes_family, max_family_members: includes_family ? input.max_family_members : 0 };
      if (Object.entries(next).some(([key, value]) => db.policy[key as keyof typeof next] !== value)) db.policy = { ...db.policy, ...next, version: db.policy.version + 1 };
      return HttpResponse.json(answer());
    }),
    http.put('*/v1/payroll/ticket-policy/costs/:nationality', async ({ params, request }) => {
      const { amount, expected_version } = (await request.json()) as Omit<TicketCostInput, 'amount'> & { amount: number | null };
      const code = String(params.nationality);
      if (!isNationalityCode(code)) return refused(404);
      if (amount !== null && (amount < 0 || amount > 1_000_000_000)) return refused(400, { field: 'amount', code: 'OUT_OF_RANGE' });
      if (expected_version !== db.policy.version) return refused(409, STALE);
      if ((db.amounts.get(code) ?? null) !== amount) {
        if (amount === null) db.amounts.delete(code);
        else db.amounts.set(code, amount);
        db.policy = { ...db.policy, version: db.policy.version + 1 };
      }
      return HttpResponse.json(answer());
    }),
  ];
}
