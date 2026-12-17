import { addDays } from '@datropix/date-utils';
import { http, HttpResponse, type RequestHandler } from 'msw';
import type {
  Assignment,
  DamageCase,
  DamageDecisionInput,
  DamageInput,
  DamageUpdate,
  ObjectionAnswerInput,
  ObjectionInput,
  PaymentInput,
  ToldInput,
  ToldVia,
  WaiveInput,
} from '@/modules/custody/custodyTypes';
import { type FilesDb, fileCounts, seedFile } from './filesHandlers';

/**
 * Damage cases for `custodyHandlers.ts` (T-0154 B3: `backend/crates/custody/src/{damage,objections}.rs`), with the
 * server's refusals. Payroll is not played: a test sets `deducted_amount` or `in_payroll` itself. Synthetic data only.
 */

const NOW = '2026-12-05T07:00:00Z';

export interface DamageStore {
  cases: DamageCase[];
  /** Cases the signed-in user decided: somebody else answers the objection to them. */
  decidedByMe: Set<string>;
  /** The file store, for the papers of a case: {@link linkDamageFiles}. */
  files?: FilesDb;
}

const FILE_OWNER = 'custody_damage_case';

interface Custody {
  damage: DamageStore;
  assignments: Assignment[];
  meEmployeeId: string;
  today: string;
}

/** The labour court: 15 working days, three weeks without holidays. The company: the setting's 30 days. */
const courtFrom = (day: string) => addDays(day, 21);
const companyFrom = (day: string) => addDays(day, 30);
const monthAfter = (day: string) => {
  const [year, month] = day.split('-').map(Number) as [number, number];
  return new Date(Date.UTC(year, month, 1)).toISOString().slice(0, 10);
};

const causeOf = (item: Assignment): DamageCase['cause'] | null =>
  item.condition_in === 'LOST' ? 'LOST' : item.condition_in === 'DAMAGED' ? 'DAMAGED' : (item.accessories_missing ?? []).length > 0 ? 'ACCESSORIES_MISSING' : null;

export function addCase(db: Custody, item: Assignment, input: DamageUpdate): DamageCase {
  const created: DamageCase = {
    id: `c5000000-0000-4000-8000-${(db.damage.cases.length + 1).toString(16).padStart(12, '0')}`,
    assignment_id: item.id,
    employee_id: item.employee_id,
    asset_code: item.asset_code,
    asset_name: item.asset_name,
    cause: causeOf(item) ?? 'DAMAGED',
    ...input,
    status: 'OPEN',
    decided_at: null,
    decision_reason: null,
    charge_amount: null,
    due_amount: null,
    recovery: null,
    objection_deadline: null,
    may_object: false,
    objection: null,
    deduct_from: null,
    deducted_amount: 0,
    in_payroll: 0,
    remaining: 0,
    paid_amount: null,
    paid_on: null,
    payment_reference: null,
    waive_reason: null,
    closed_at: null,
    created_at: NOW,
  };
  db.damage.cases.push(created);
  return created;
}

/** The time to object starts only when he is told: {@link tellCase}. */
export function decideCase(item: DamageCase, input: DamageDecisionInput): void {
  Object.assign(item, { decided_at: NOW, decision_reason: input.reason });
  if (input.outcome === 'NO_CHARGE') return void Object.assign(item, { status: 'NOT_CHARGED', closed_at: NOW });
  Object.assign(item, {
    status: 'CHARGED',
    charge_amount: input.charge_amount,
    due_amount: input.charge_amount,
    recovery: input.recovery,
  });
}

/** He was told (`damage::write_told`): both last days, and the first month that may deduct. */
export function tellCase(item: DamageCase, on: string, via: ToldVia): void {
  const company = companyFrom(on);
  Object.assign(item, {
    told_on: on,
    told_via: via,
    objection_deadline: company,
    court_deadline: courtFrom(on),
    deduct_from: item.recovery === 'PAYROLL' ? monthAfter(company) : null,
  });
}

const untold = (item: DamageCase) => item.status === 'CHARGED' && !item.told_on;

/** Who may open, add and remove the papers of a case: `custody/src/damage_files.rs`. */
export function linkDamageFiles(db: Custody, files: FilesDb): void {
  db.damage.files = files;
  files.modules[FILE_OWNER] = (id, action) => {
    const item = db.damage.cases.find((candidate) => candidate.id === id);
    if (!item) return { status: 404 };
    if (action === 'open') return null;
    if (item.employee_id === db.meEmployeeId) return { status: 403 };
    const allowed = item.status === 'OPEN' || (action !== 'remove' && item.status === 'CHARGED');
    return allowed ? null : { status: 409, field: 'status', code: 'CASE_CLOSED' };
  };
}

/**
 * For the demo: a phone of the signed-in user with an amount he may object to, a colleague's item that waits for the
 * decision, one with an objection to answer, one he was not told of, and a lost one without a case.
 */
export function seedDamage(db: Custody, colleagueId: string): void {
  const back = (n: number, employeeId: string, name: string, over: Partial<Assignment>): Assignment => {
    const item: Assignment = {
      ...db.assignments[1]!,
      id: `c1000000-0000-4000-8000-0000000001${n}`,
      asset_code: `IT-01${n}`,
      asset_name: name,
      employee_id: employeeId,
      status: 'RETURNED',
      returned_on: addDays(db.today, -2),
      ...over,
    };
    db.assignments.push(item);
    return item;
  };
  const mine = addCase(db, back(10, db.meEmployeeId, 'جوال ميداني', { condition_in: 'DAMAGED' }), { description: 'الشاشة مكسورة والجهاز لا يعمل.', estimated_cost: 120_000 });
  decideCase(mine, { outcome: 'CHARGE', charge_amount: 90_000, recovery: 'PAYROLL', reason: 'سقط الجهاز أثناء استخدامه خارج العمل.' });
  if (db.damage.files) seedFile(db.damage.files, FILE_OWNER, mine.id, { name: 'photo.jpg' });
  addCase(db, back(11, colleagueId, 'جهاز لوحي', { condition_in: 'GOOD', accessories: ['شاحن', 'قلم'], accessories_missing: ['قلم'] }), { description: 'لم يُعَد القلم مع الجهاز.', estimated_cost: 35_000 });
  const objected = addCase(db, back(12, colleagueId, 'عدة قياس', { condition_in: 'LOST' }), { description: 'لم توجد العدة عند الجرد.', estimated_cost: 60_000 });
  decideCase(objected, { outcome: 'CHARGE', charge_amount: 60_000, recovery: 'DIRECT', reason: 'كانت في عهدته يوم الجرد.' });
  tellCase(objected, db.today, 'OPENED');
  objected.objection = { status: 'SUBMITTED', text: 'سلّمتها لزميلي بطلب من المدير.', submitted_at: NOW, answered_at: null, answer_reason: null };
  const unaware = addCase(db, back(14, colleagueId, 'كاميرا', { condition_in: 'DAMAGED' }), { description: 'العدسة مخدوشة ولا تصلح للتصوير.', estimated_cost: 80_000 });
  decideCase(unaware, { outcome: 'CHARGE', charge_amount: 40_000, recovery: 'PAYROLL', reason: 'حُفظت دون غطاء.' });
  back(13, colleagueId, 'مفتاح المستودع', { condition_in: 'LOST' });
}

function shown(db: Custody, item: DamageCase): DamageCase {
  const charged = item.status === 'CHARGED';
  return {
    ...item,
    // As the server: also before he was told, when no last day exists yet.
    may_object: charged && item.objection === null && (!item.objection_deadline || db.today <= item.objection_deadline),
    may_answer: charged && item.objection?.status === 'SUBMITTED' && item.employee_id !== db.meEmployeeId && !db.damage.decidedByMe.has(item.id),
    file_count: fileCounts(db.damage.files, FILE_OWNER, item.id).file_count,
    remaining: charged ? (item.due_amount ?? 0) - item.deducted_amount : 0,
  };
}

function error(status: number, code: string, details: Array<{ field: string; code: string }> = []) {
  return HttpResponse.json({ error: { code, message: 'mock', request_id: 'mock-request', details } }, { status });
}
const conflict = (field: string, code: string) => error(409, 'CONFLICT', [{ field, code }]);
const invalid = (field: string, code: string) => error(400, 'VALIDATION_FAILED', [{ field, code }]);

export function createDamageHandlers(db: Custody): RequestHandler[] {
  const find = (id: unknown) => db.damage.cases.find((item) => item.id === id);
  const answer = (item: DamageCase, status = 200) => HttpResponse.json(shown(db, item), { status });
  const isOpen = (item: DamageCase) => item.status === 'CHARGED' && item.objection?.status === 'SUBMITTED';
  /** One step of HR on somebody else's case. */
  const managed = <T>(path: string, step: (item: DamageCase, input: T) => Response | null) =>
    http.post(`*/v1/custody/damage-cases/:caseId/${path}`, async ({ params, request }) => {
      const item = find(params.caseId);
      if (!item) return error(404, 'NOT_FOUND');
      if (item.employee_id === db.meEmployeeId) return invalid('employee_id', 'OWN_CUSTODY');
      return (step(item, (await request.json()) as T) as HttpResponse<never> | null) ?? answer(item);
    });
  /** One step of the employee on his own case. */
  const mine = (path: string, step: (item: DamageCase, input: ObjectionInput) => Response | null) =>
    http.post(`*/v1/custody/damage-cases/:caseId/${path}`, async ({ params, request }) => {
      const item = find(params.caseId);
      if (!item || item.employee_id !== db.meEmployeeId) return error(404, 'NOT_FOUND');
      return (step(item, (await request.json().catch(() => ({}))) as ObjectionInput) as HttpResponse<never> | null) ?? answer(item);
    });

  return [
    http.get('*/v1/custody/damage-cases', ({ request }) => {
      const query = new URL(request.url).searchParams;
      const is = (key: string, value: string) => !query.get(key) || query.get(key) === value;
      const items = [...db.damage.cases]
        .reverse()
        .filter((item) => is('employee_id', item.employee_id) && is('status', item.status) && (query.get('objection_open') !== 'true' || isOpen(item)) && (query.get('not_told') !== 'true' || untold(item)));
      return HttpResponse.json({ items: items.map((item) => shown(db, item)), page: { has_more: false, next_cursor: null } });
    }),
    http.post('*/v1/custody/damage-cases', async ({ request }) => {
      const { assignment_id: id, ...facts } = (await request.json()) as DamageInput;
      const item = db.assignments.find((candidate) => candidate.id === id);
      if (!item) return error(404, 'NOT_FOUND');
      if (item.employee_id === db.meEmployeeId) return invalid('employee_id', 'OWN_CUSTODY');
      if (item.status !== 'RETURNED' || !causeOf(item)) return conflict('assignment_id', 'NO_DAMAGE');
      if (db.damage.cases.some((other) => other.assignment_id === id)) return conflict('assignment_id', 'CASE_EXISTS');
      return answer(addCase(db, item, facts), 201);
    }),
    http.get('*/v1/custody/damage-cases/:caseId', ({ params }) => {
      const item = find(params.caseId);
      return item ? answer(item) : error(404, 'NOT_FOUND');
    }),
    http.put('*/v1/custody/damage-cases/:caseId', async ({ params, request }) => {
      const item = find(params.caseId);
      if (!item) return error(404, 'NOT_FOUND');
      if (item.status !== 'OPEN') return conflict('status', 'ALREADY_DECIDED');
      Object.assign(item, (await request.json()) as DamageUpdate);
      return answer(item);
    }),
    managed<DamageDecisionInput>('decision', (item, input) => {
      if (item.status !== 'OPEN') return conflict('status', 'ALREADY_DECIDED');
      if ((input.charge_amount ?? 0) > item.estimated_cost) return invalid('charge_amount', 'ABOVE_COST');
      decideCase(item, input);
      db.damage.decidedByMe.add(item.id);
      return null;
    }),
    mine('seen', (item) => {
      if (untold(item)) tellCase(item, db.today, 'OPENED');
      return null;
    }),
    managed<ToldInput>('told', (item, input) => {
      if (item.status !== 'CHARGED') return conflict('status', 'NOT_CHARGED');
      if (!untold(item)) return conflict('told_on', 'ALREADY_TOLD');
      if (input.told_on > db.today) return invalid('told_on', 'IN_THE_FUTURE');
      if (input.told_on < item.decided_at!.slice(0, 10)) return invalid('told_on', 'BEFORE_DECISION');
      if (input.told_via === 'OPENED') return invalid('told_via', 'NOT_ALLOWED');
      tellCase(item, input.told_on, input.told_via);
      return null;
    }),
    mine('objection', (item, input) => {
      if (item.status !== 'CHARGED') return conflict('status', 'NOT_CHARGED');
      // Who objects knows of the charge.
      if (untold(item)) tellCase(item, db.today, 'OPENED');
      if (item.objection) return conflict('status', 'OBJECTION_EXISTS');
      if (!shown(db, item).may_object) return conflict('objection_deadline', 'OBJECTION_DEADLINE_PASSED');
      item.objection = { status: 'SUBMITTED', text: input.text, submitted_at: NOW, answered_at: null, answer_reason: null };
      item.in_payroll = 0;
      return null;
    }),
    mine('objection/withdraw', (item) => {
      if (!isOpen(item)) return conflict('status', 'OBJECTION_NOT_OPEN');
      item.objection!.status = 'WITHDRAWN';
      return null;
    }),
    managed<ObjectionAnswerInput>('objection/answer', (item, input) => {
      if (!isOpen(item)) return conflict('status', 'OBJECTION_NOT_OPEN');
      if (db.damage.decidedByMe.has(item.id)) return error(403, 'FORBIDDEN', [{ field: 'status', code: 'DECIDER_CANNOT_ANSWER' }]);
      Object.assign(item.objection!, { status: input.outcome, answered_at: NOW, answer_reason: input.reason });
      if (input.outcome === 'ACCEPTED') Object.assign(item, { status: 'NOT_CHARGED', due_amount: 0, closed_at: NOW });
      if (input.outcome === 'REDUCED') item.due_amount = input.amount!;
      if (item.recovery === 'PAYROLL') item.deduct_from = `${db.today.slice(0, 7)}-01`;
      return null;
    }),
    managed<WaiveInput>('waive', (item, input) => {
      if (item.status !== 'CHARGED') return conflict('status', 'NOT_CHARGED');
      Object.assign(item, { status: 'WAIVED', waive_reason: input.reason, in_payroll: 0, closed_at: NOW });
      return null;
    }),
    managed<PaymentInput>('payment', (item, input) => {
      if (item.status !== 'CHARGED') return conflict('status', 'NOT_CHARGED');
      if (isOpen(item)) return conflict('status', 'OBJECTION_OPEN');
      if (input.amount !== shown(db, item).remaining) return conflict('amount', 'STALE');
      Object.assign(item, { status: 'RECOVERED', paid_amount: input.amount, paid_on: input.paid_on, payment_reference: input.reference ?? null, in_payroll: 0, closed_at: NOW });
      return null;
    }),
  ];
}
