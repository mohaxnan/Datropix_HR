import { addDays, todayCivilDate } from '@datropix/date-utils';
import { http, HttpResponse, type RequestHandler } from 'msw';
import type {
  Penalty,
  PenaltyPreviewInput,
  PenaltyProposal,
  Violation,
  ViolationInput,
  ViolationType,
  ViolationTypeInput,
  ViolationTypeUpdate,
} from '@/modules/discipline/disciplineTypes';
import { type PeopleDb, createPeopleDb } from './peopleData';

/**
 * MSW handlers for `/v1/discipline/*` (T-0124 contract): the violation table, preview (180-day
 * look-back, occurrence capped at 4, money from a synthetic basic salary), record (PENDING_APPROVAL
 * + approval request id), list, get. `decideViolation` stands in for the approvals decision.
 * Synthetic data only.
 */

const T0 = '2026-12-01T07:00:00Z';
const pad = (n: number) => n.toString(16).padStart(12, '0');
const uuid = (prefix: string, n: number) => `${prefix}-0000-4000-8000-${pad(n)}`;
/** Every synthetic employee earns this basic (halalas / month): 9,000 SAR → 300 SAR a day. */
export const MOCK_BASIC = 900_000;
const LOOK_BACK_DAYS = 180;

export interface DisciplineDb {
  people: PeopleDb;
  types: ViolationType[];
  violations: Violation[];
  today: string;
  seq: number;
}

const warning: Penalty = { kind: 'WRITTEN_WARNING', deduction_bp: null, suspension_days: null };
const deduction = (bp: number): Penalty => ({ kind: 'DEDUCTION', deduction_bp: bp, suspension_days: null });
const suspension = (days: number): Penalty => ({ kind: 'SUSPENSION', deduction_bp: null, suspension_days: days });
const dismissal: Penalty = { kind: 'DISMISSAL_WITHOUT_AWARD', deduction_bp: null, suspension_days: null };

function type(n: number, code: string, category: string, name_ar: string, name_en: string, penalties: Penalty[], needs_verification = false): ViolationType {
  return { id: uuid('d0000000', n), code, category, name_ar, name_en, penalties, active: true, needs_verification, updated_at: T0 };
}

export function proposalFor(db: DisciplineDb, input: PenaltyPreviewInput): PenaltyProposal | null {
  const kind = db.types.find((candidate) => candidate.code === input.violation_code);
  if (!kind) return null;
  // Labour Law Art. 68 (T-0128): APPROVED penalties notified (else decided) in the 180 days up to the occurrence.
  const from = addDays(input.occurred_on, -LOOK_BACK_DAYS);
  const prior = db.violations.filter((v) => {
    const notified = (v.notified_at ?? v.decided_at)?.slice(0, 10);
    return (
      v.employee_id === input.employee_id &&
      v.violation_code === input.violation_code &&
      v.status === 'APPROVED' &&
      notified !== undefined &&
      notified >= from &&
      notified <= input.occurred_on
    );
  }).length;
  const occurrence = Math.min(prior + 1, 4);
  const penalty = kind.penalties[occurrence - 1] ?? kind.penalties[kind.penalties.length - 1]!;
  const daily = Math.round(MOCK_BASIC / 30);
  const amount =
    penalty.kind === 'DEDUCTION'
      ? Math.round((MOCK_BASIC * (penalty.deduction_bp ?? 0)) / 300_000)
      : penalty.kind === 'SUSPENSION'
        ? Math.round((MOCK_BASIC * (penalty.suspension_days ?? 0)) / 30)
        : 0;
  const warnings: string[] = [];
  if (penalty.kind === 'DISMISSAL_WITH_AWARD' || penalty.kind === 'DISMISSAL_WITHOUT_AWARD') warnings.push('DISMISSAL_NEEDS_EOS');
  if (kind.needs_verification) warnings.push('TABLE_NEEDS_VERIFICATION');
  return {
    employee_id: input.employee_id,
    violation_code: input.violation_code,
    occurred_on: input.occurred_on,
    prior_count: prior,
    occurrence,
    penalty,
    daily_wage: daily,
    deduction_amount: amount,
    warnings,
  };
}

function record(db: DisciplineDb, input: ViolationInput): Violation {
  const proposal = proposalFor(db, input)!;
  const kind = db.types.find((candidate) => candidate.code === input.violation_code)!;
  const money = proposal.penalty.kind === 'DEDUCTION' || proposal.penalty.kind === 'SUSPENSION';
  const violation: Violation = {
    id: uuid('d1000000', ++db.seq),
    employee_id: input.employee_id,
    violation_code: input.violation_code,
    violation_name_ar: kind.name_ar,
    violation_name_en: kind.name_en,
    occurred_on: input.occurred_on,
    // The server's default is today (contract `ViolationInput.discovered_on`).
    discovered_on: input.discovered_on ?? db.today,
    investigation_notes: input.investigation_notes,
    occurrence: proposal.occurrence,
    prior_count: proposal.prior_count,
    penalty: proposal.penalty,
    daily_wage: proposal.daily_wage,
    deduction_amount: proposal.deduction_amount,
    deducted_amount: 0,
    deduction_status: money ? 'PENDING' : 'NONE',
    deduct_month: money ? input.occurred_on.slice(0, 7) : null,
    deducted_at: null,
    payroll_run_id: null,
    warnings: proposal.warnings,
    status: 'PENDING_APPROVAL',
    approval_request_id: uuid('d2000000', db.seq),
    decided_at: null,
    notified_at: null,
    created_at: T0,
  };
  db.violations.push(violation);
  return violation;
}

/** The approvals decision (approved / rejected). */
export function decideViolation(db: DisciplineDb, id: string, approved: boolean): void {
  const violation = db.violations.find((candidate) => candidate.id === id);
  if (violation?.status !== 'PENDING_APPROVAL') return;
  Object.assign(violation, {
    status: approved ? 'APPROVED' : 'REJECTED',
    decided_at: T0,
    // The employee is notified the day after the violation (keeps the seeded repeats inside 180 days).
    notified_at: approved ? `${addDays(violation.occurred_on, 1)}T09:00:00Z` : null,
    deduction_status: violation.deduction_status === 'NONE' ? 'NONE' : approved ? 'SCHEDULED' : 'CANCELLED',
  });
}

/** Seeds: 4 types (one needing verification) + employee 1 late twice (one approved, one pending), employee 2 absent once (approved). */
export function createDisciplineDb({
  people = createPeopleDb(),
  today = todayCivilDate(),
  withViolations = true,
}: { people?: PeopleDb; today?: string; withViolations?: boolean } = {}): DisciplineDb {
  const db: DisciplineDb = {
    people,
    today,
    seq: 0,
    violations: [],
    types: [
      type(1, 'late_up_to_15_min', 'WORK_HOURS', 'التأخر عن العمل حتى 15 دقيقة', 'Late up to 15 minutes', [warning, deduction(500), deduction(1_000), deduction(2_000)]),
      type(2, 'absence_one_day', 'WORK_HOURS', 'الغياب يومًا دون عذر', 'Absence of one day without excuse', [deduction(20_000), deduction(30_000), suspension(4), dismissal]),
      type(3, 'smoking_in_banned_area', 'WORK_ORGANISATION', 'التدخين في الأماكن المحظورة', 'Smoking in a banned area', [warning, deduction(2_500), deduction(5_000), suspension(1)], true),
      type(4, 'assault_at_work', 'BEHAVIOUR', 'الاعتداء على الزملاء', 'Assault on co-workers', [dismissal, dismissal, dismissal, dismissal]),
    ],
  };
  const [first, second] = people.employees;
  if (!withViolations || !first || !second) return db;
  const late = record(db, { employee_id: first.id, violation_code: 'late_up_to_15_min', occurred_on: addDays(today, -30), investigation_notes: 'تأخر 12 دقيقة دون عذر.' });
  decideViolation(db, late.id, true);
  record(db, { employee_id: first.id, violation_code: 'late_up_to_15_min', occurred_on: addDays(today, -5), investigation_notes: 'تأخر 10 دقائق، ذكر أن السبب زحمة الطريق.' });
  const absent = record(db, { employee_id: second.id, violation_code: 'absence_one_day', occurred_on: addDays(today, -12), investigation_notes: 'غياب يوم دون إشعار مسبق.' });
  decideViolation(db, absent.id, true);
  return db;
}

function error(status: number, code: string, details: Array<{ field: string; code: string }> = []) {
  return HttpResponse.json({ error: { code, message: 'mock', request_id: 'mock-request', details } }, { status });
}

export function createDisciplineHandlers(db: DisciplineDb): RequestHandler[] {
  return [
    http.get('*/v1/discipline/violation-types', () => HttpResponse.json({ items: db.types })),
    http.post('*/v1/discipline/violation-types', async ({ request }) => {
      const input = (await request.json()) as ViolationTypeInput;
      if (db.types.some((candidate) => candidate.code === input.code)) return error(409, 'CONFLICT', [{ field: 'code', code: 'DUPLICATE' }]);
      const created = { ...type(db.types.length + 1, input.code, input.category, input.name_ar, input.name_en, input.penalties), active: input.active };
      db.types.push(created);
      return HttpResponse.json(created, { status: 201 });
    }),
    http.put('*/v1/discipline/violation-types/:code', async ({ params, request }) => {
      const existing = db.types.find((candidate) => candidate.code === String(params.code));
      if (!existing) return error(404, 'NOT_FOUND');
      const input = (await request.json()) as ViolationTypeUpdate;
      Object.assign(existing, input, { needs_verification: false, updated_at: T0 });
      return HttpResponse.json(existing);
    }),
    http.post('*/v1/discipline/violations/preview', async ({ request }) => {
      const input = (await request.json()) as PenaltyPreviewInput;
      const proposal = proposalFor(db, input);
      return proposal ? HttpResponse.json(proposal) : error(422, 'VALIDATION_FAILED', [{ field: 'violation_code', code: 'UNKNOWN' }]);
    }),
    http.get('*/v1/discipline/violations', ({ request }) => {
      const query = new URL(request.url).searchParams;
      const status = query.get('status');
      const employee = query.get('employee_id');
      const items = [...db.violations].reverse().filter((v) => (!status || v.status === status) && (!employee || v.employee_id === employee));
      return HttpResponse.json({ items, page: { has_more: false, next_cursor: null } });
    }),
    http.post('*/v1/discipline/violations', async ({ request }) => {
      const input = (await request.json()) as ViolationInput;
      if (!db.people.employees.some((employee) => employee.id === input.employee_id)) return error(422, 'VALIDATION_FAILED', [{ field: 'employee_id', code: 'NOT_FOUND' }]);
      if (!db.types.some((candidate) => candidate.code === input.violation_code && candidate.active))
        return error(422, 'VALIDATION_FAILED', [{ field: 'violation_code', code: 'UNKNOWN' }]);
      if (input.occurred_on > db.today) return error(422, 'VALIDATION_FAILED', [{ field: 'occurred_on', code: 'IN_THE_FUTURE' }]);
      // Labour Law Art. 69 (T-0128): no charge for a violation discovered more than 30 days ago.
      if (input.discovered_on && input.discovered_on < addDays(db.today, -30))
        return error(422, 'VALIDATION_FAILED', [{ field: 'discovered_on', code: 'DISCOVERED_OVER_30_DAYS_AGO' }]);
      return HttpResponse.json(record(db, input), { status: 201 });
    }),
    http.get('*/v1/discipline/violations/:id', ({ params }) => {
      const violation = db.violations.find((candidate) => candidate.id === String(params.id));
      return violation ? HttpResponse.json(violation) : error(404, 'NOT_FOUND');
    }),
  ];
}
