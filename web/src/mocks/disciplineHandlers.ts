import { addDays, todayCivilDate } from '@datropix/date-utils';
import { http, HttpResponse, type RequestHandler } from 'msw';
import type {
  MyViolation,
  Objection,
  ObjectionDecisionInput,
  Penalty,
  PenaltyPreviewInput,
  PenaltyProposal,
  Violation,
  ViolationEvent,
  ViolationEventKind,
  ViolationInput,
  ViolationTimeline,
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
/** T-0142: statement window (company default), objection period and answer period (Art. 72). */
export const STATEMENT_WINDOW_DAYS = 5;
const OBJECTION_DAYS = 30;
const ANSWER_DAYS = 15;

export interface DisciplineDb {
  people: PeopleDb;
  types: ViolationType[];
  violations: Violation[];
  objections: Objection[];
  /** Case events per violation id (the timeline). */
  events: Map<string, ViolationEvent[]>;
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
    // T-0244 S5: given up when a skipped payroll month was closed.
    waived_at: null,
    waive_reason: null,
    payroll_run_id: null,
    warnings: proposal.warnings,
    status: 'PENDING_APPROVAL',
    approval_request_id: uuid('d2000000', db.seq),
    decided_at: null,
    notified_at: null,
    created_at: `${db.today}T07:00:00Z`,
    // T-0142: the statement window (company setting, default 5 days) starts at recording.
    statement_due_on: addDays(db.today, STATEMENT_WINDOW_DAYS),
    statement: null,
    statement_submitted_at: null,
    acknowledged_at: null,
    objection_deadline: null,
    objection_id: null,
    objection_status: null,
    effective_amount: proposal.deduction_amount,
    // Art. 69: imposed at most 30 days after the investigation ends (backend T-0142).
    decision_due_on: addDays(addDays(db.today, STATEMENT_WINDOW_DAYS), 30),
  };
  db.violations.push(violation);
  db.events.set(violation.id, [event('RECORDED', violation.created_at), event('CHARGE_NOTIFIED', violation.created_at)]);
  return violation;
}

function event(kind: ViolationEventKind, at: string, outcome: string | null = null, text: string | null = null): ViolationEvent {
  return { kind, at, outcome, text, actor_membership_id: null };
}

function addEvent(db: DisciplineDb, id: string, item: ViolationEvent): void {
  db.events.set(id, [...(db.events.get(id) ?? []), item]);
}

/** The approvals decision (approved / rejected). `notifiedOn` = the day the employee is told (default: the day after the violation). */
export function decideViolation(db: DisciplineDb, id: string, approved: boolean, notifiedOn?: string): void {
  const violation = db.violations.find((candidate) => candidate.id === id);
  if (violation?.status !== 'PENDING_APPROVAL') return;
  // The employee is notified the day after the violation (keeps the seeded repeats inside 180 days).
  const notified = notifiedOn ?? addDays(violation.occurred_on, 1);
  const at = `${notified}T09:00:00Z`;
  Object.assign(violation, {
    status: approved ? 'APPROVED' : 'REJECTED',
    decided_at: at,
    notified_at: approved ? at : null,
    // Art. 72: 30 days from notification (the real server skips official holidays).
    objection_deadline: approved ? addDays(notified, OBJECTION_DAYS) : null,
    deduction_status: violation.deduction_status === 'NONE' ? 'NONE' : approved ? 'SCHEDULED' : 'CANCELLED',
    effective_amount: approved ? violation.deduction_amount : 0,
  });
  addEvent(db, id, event('DECIDED', at, approved ? 'APPROVED' : 'REJECTED'));
  if (approved) addEvent(db, id, event('DECISION_NOTIFIED', at));
}

/** The employee objects (T-0142): one per violation, APPROVED only, until the deadline. */
export function fileObjection(db: DisciplineDb, id: string, text: string, on: string = db.today): Objection {
  const violation = db.violations.find((candidate) => candidate.id === id)!;
  const at = `${on}T08:00:00Z`;
  const objection: Objection = {
    id: uuid('d3000000', ++db.seq),
    violation_id: id,
    employee_id: violation.employee_id,
    status: 'SUBMITTED',
    text,
    submitted_at: at,
    objection_deadline: violation.objection_deadline ?? on,
    answer_due_on: addDays(on, ANSWER_DAYS),
    overdue: addDays(on, ANSWER_DAYS) < db.today,
    unanswered_at: null,
    withdrawn_at: null,
    decided_at: null,
    decision_reason: null,
    penalty_amount: violation.deduction_amount,
    amended_amount: null,
    refund_due: 0,
    refunded_amount: 0,
  };
  db.objections.push(objection);
  Object.assign(violation, {
    objection_id: objection.id,
    objection_status: 'SUBMITTED',
    deduction_status: violation.deduction_status === 'NONE' || violation.deduction_status === 'DEDUCTED' ? violation.deduction_status : 'ON_HOLD',
  });
  addEvent(db, id, event('OBJECTION_SUBMITTED', at, null, text));
  return objection;
}

/** The company answers an objection (accept / amend / reject); money already deducted above the new amount is due back. */
export function decideObjection(db: DisciplineDb, objection: Objection, input: ObjectionDecisionInput): void {
  const violation = db.violations.find((candidate) => candidate.id === objection.violation_id)!;
  const effective = input.outcome === 'ACCEPTED' ? 0 : input.outcome === 'AMENDED' ? (input.amended_amount ?? 0) : objection.penalty_amount;
  const at = `${db.today}T10:00:00Z`;
  Object.assign(objection, {
    status: input.outcome,
    decided_at: at,
    decision_reason: input.reason,
    amended_amount: input.outcome === 'AMENDED' ? input.amended_amount : null,
    overdue: false,
    refund_due: Math.max(0, violation.deducted_amount - effective),
  });
  Object.assign(violation, {
    objection_status: input.outcome,
    effective_amount: effective,
    deduction_status:
      violation.deduction_status === 'ON_HOLD' ? (effective === 0 ? 'CANCELLED' : 'SCHEDULED') : violation.deduction_status,
  });
  addEvent(db, violation.id, event('OBJECTION_ANSWERED', at, input.outcome, input.reason));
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
    objections: [],
    events: new Map(),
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
  // Decided 25 days ago and already deducted; the employee objected 20 days ago → answer overdue (T-0142).
  decideViolation(db, absent.id, true, addDays(today, -25));
  Object.assign(absent, { deduction_status: 'DEDUCTED', deducted_amount: absent.deduction_amount, deducted_at: `${addDays(today, -15)}T12:00:00Z` });
  fileObjection(db, absent.id, 'كنت في مراجعة طبية طارئة وأرفقت التقرير لمديري.', addDays(today, -20));
  return db;
}

/** One violation as the employee sees it (T-0131 / T-0142): no investigation notes, warnings or HR links. */
export function toMyViolation(v: Violation): MyViolation {
  const mine: Record<string, unknown> = { ...v };
  for (const hrOnly of ['investigation_notes', 'warnings', 'approval_request_id', 'payroll_run_id', 'decision_due_on', 'waived_at', 'waive_reason']) delete mine[hrOnly];
  return mine as unknown as MyViolation;
}

/** The timeline of one case (oldest first) with its deadlines. */
export function timelineOf(db: DisciplineDb, v: Violation): ViolationTimeline {
  const objection = db.objections.find((candidate) => candidate.id === v.objection_id);
  return {
    violation_id: v.id,
    employee_id: v.employee_id,
    status: v.status,
    statement_due_on: v.statement_due_on,
    objection_deadline: v.objection_deadline,
    answer_due_on: objection?.answer_due_on ?? null,
    events: db.events.get(v.id) ?? [],
  };
}

/** The employee's statement (PENDING_APPROVAL, once, inside the window). Returns an error code or null. */
export function submitStatement(db: DisciplineDb, v: Violation, text: string): string | null {
  if (v.status !== 'PENDING_APPROVAL' || v.statement_submitted_at) return 'ALREADY_SUBMITTED';
  if (v.statement_due_on && db.today > v.statement_due_on) return 'WINDOW_CLOSED';
  const at = `${db.today}T06:40:00Z`;
  Object.assign(v, { statement: text, statement_submitted_at: at });
  addEvent(db, v.id, event('STATEMENT_SUBMITTED', at, null, text));
  return null;
}

export function acknowledge(db: DisciplineDb, v: Violation): void {
  if (v.status !== 'APPROVED' || v.acknowledged_at) return;
  v.acknowledged_at = `${db.today}T07:15:00Z`;
  addEvent(db, v.id, event('ACKNOWLEDGED', v.acknowledged_at));
}

export function withdrawObjection(db: DisciplineDb, v: Violation): Objection | null {
  const objection = db.objections.find((candidate) => candidate.id === v.objection_id);
  if (objection?.status !== 'SUBMITTED') return null;
  const at = `${db.today}T11:00:00Z`;
  Object.assign(objection, { status: 'WITHDRAWN', withdrawn_at: at, overdue: false });
  Object.assign(v, { objection_status: 'WITHDRAWN', deduction_status: v.deduction_status === 'ON_HOLD' ? 'SCHEDULED' : v.deduction_status });
  addEvent(db, v.id, event('OBJECTION_WITHDRAWN', at));
  return objection;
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
    http.get('*/v1/discipline/violations/:id/timeline', ({ params }) => {
      const violation = db.violations.find((candidate) => candidate.id === String(params.id));
      return violation ? HttpResponse.json(timelineOf(db, violation)) : error(404, 'NOT_FOUND');
    }),
    http.get('*/v1/discipline/objections', ({ request }) => {
      const query = new URL(request.url).searchParams;
      const status = query.get('status');
      const overdue = query.get('overdue') === 'true';
      const employee = query.get('employee_id');
      const items = [...db.objections]
        .reverse()
        .filter((o) => (!status || o.status === status) && (!overdue || o.overdue) && (!employee || o.employee_id === employee));
      return HttpResponse.json({ items, page: { has_more: false, next_cursor: null } });
    }),
    http.get('*/v1/discipline/objections/:id', ({ params }) => {
      const objection = db.objections.find((candidate) => candidate.id === String(params.id));
      return objection ? HttpResponse.json(objection) : error(404, 'NOT_FOUND');
    }),
    http.post('*/v1/discipline/objections/:id/decision', async ({ params, request }) => {
      const objection = db.objections.find((candidate) => candidate.id === String(params.id));
      if (!objection) return error(404, 'NOT_FOUND');
      if (objection.status !== 'SUBMITTED') return error(409, 'CONFLICT', [{ field: 'status', code: 'ALREADY_DECIDED' }]);
      const input = (await request.json()) as ObjectionDecisionInput;
      if (input.outcome === 'AMENDED' && (input.amended_amount ?? 0) >= objection.penalty_amount)
        return error(422, 'VALIDATION_FAILED', [{ field: 'amended_amount', code: 'NOT_REDUCED' }]);
      decideObjection(db, objection, input);
      return HttpResponse.json(objection);
    }),
    // Cancelling a case = cancelling its approval request (falls through for other requests).
    http.post('*/v1/approvals/requests/:id/cancel', ({ params }) => {
      const violation = db.violations.find((candidate) => candidate.approval_request_id === String(params.id));
      if (!violation) return undefined;
      if (violation.status !== 'PENDING_APPROVAL') return error(409, 'CONFLICT', [{ field: 'status', code: 'NOT_CANCELLABLE' }]);
      Object.assign(violation, { status: 'CANCELLED', deduction_status: violation.deduction_status === 'NONE' ? 'NONE' : 'CANCELLED' });
      addEvent(db, violation.id, event('DECIDED', `${db.today}T12:00:00Z`, 'CANCELLED'));
      return HttpResponse.json({ id: params.id, status: 'CANCELLED' });
    }),
  ];
}
