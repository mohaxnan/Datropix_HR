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
  ViolationCategory,
  ViolationCategoryInput,
  ViolationEvent,
  ViolationEventKind,
  ViolationExemption,
  ViolationExemptionInput,
  ViolationInput,
  ViolationLogDetail,
  ViolationLogEntry,
  ViolationReport,
  ViolationReportInput,
  ViolationReportUpdate,
  ViolationSeverity,
  ViolationSeverityLevel,
  ViolationTimeline,
  ViolationType,
  ViolationTypeInput,
  ViolationTypeUpdate,
} from '@/modules/discipline/disciplineTypes';
import { type FilesDb, fileCounts, takeFiles } from './filesHandlers';
import { type PeopleDb, createPeopleDb } from './peopleData';

/**
 * MSW handlers for `/v1/discipline/*` (T-0124 contract): the violation table, preview (180-day
 * look-back, money from a synthetic basic salary), record (PENDING_APPROVAL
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
  categories: ViolationCategory[];
  severities: ViolationSeverityLevel[];
  /** The settings of the company for violations recorded from now on (T-0327). */
  expiryDays: number;
  tellByTask: boolean;
  /** Nobody gets the task to tell an employee. */
  nobodyToTell: boolean;
  /** The reader may only read the violations: he is not asked to tell anybody. */
  readsOnly?: boolean;
  violations: Violation[];
  objections: Objection[];
  /** Case events per violation id (the timeline). */
  events: Map<string, ViolationEvent[]>;
  today: string;
  seq: number;
  /** What the log knows beside the violation itself (T-0299). */
  log: Map<string, LogFacts>;
  exemptions: Map<string, ViolationExemption>;
  reports: ViolationReport[];
  files?: FilesDb;
  /** The employee of the signed-in person: nobody exempts or reports himself. */
  me: string | null;
  /** Who reports and records in the mock. */
  reporter: string | null;
  /** The reader holds the right to exempt. */
  mayExempt: boolean;
  /** Opens the approval request of a report; null = none in this mock. */
  openRequest?: (report: ViolationReport) => string;
  /** That request waits with who sent it, so he may change the report. */
  isReturned?: (report: ViolationReport) => boolean;
}

interface LogFacts {
  number: number;
  severity: ViolationSeverity | null;
  occurred_time: string | null;
  share: boolean;
  reporter: string | null;
  report_id: string | null;
  /** As the setting was when it was recorded. */
  expiry_days: number;
  nobody_to_tell: boolean;
}

const warning: Penalty = { kind: 'WRITTEN_WARNING', deduction_bp: null, suspension_days: null };
const deduction = (bp: number): Penalty => ({ kind: 'DEDUCTION', deduction_bp: bp, suspension_days: null });
const suspension = (days: number): Penalty => ({ kind: 'SUSPENSION', deduction_bp: null, suspension_days: days });
const dismissal: Penalty = { kind: 'DISMISSAL_WITHOUT_AWARD', deduction_bp: null, suspension_days: null };

function type(n: number, code: string, category: string, name_ar: string, name_en: string, penalties: Penalty[], needs_verification = false): ViolationType {
  return withSources({
    id: uuid('d0000000', n),
    number: n,
    code,
    category,
    name_ar,
    name_en,
    penalties,
    active: true,
    needs_verification,
    updated_at: T0,
    source: 'LAW',
    law_penalties: penalties,
    severity: null,
    attachments_required: false,
    reason_required: true,
    applies_to: {},
  });
}

const samePenalty = (a: Penalty | undefined, b: Penalty) => !!a && a.kind === b.kind && a.deduction_bp === b.deduction_bp && a.suspension_days === b.suspension_days;

function withSources(kind: ViolationType): ViolationType {
  return { ...kind, step_sources: kind.penalties.map((penalty, index) => (samePenalty(kind.law_penalties?.[index], penalty) ? 'LAW' : 'OWN')) };
}

export function proposalFor(db: DisciplineDb, input: PenaltyPreviewInput): PenaltyProposal | null {
  const kind = db.types.find((candidate) => candidate.code === input.violation_code);
  if (!kind) return null;
  // Labour Law Art. 68 (T-0128): APPROVED penalties notified (else decided) in the 180 days up to the occurrence.
  const prior = db.violations.filter((v) => {
    const notified = (v.notified_at ?? v.decided_at)?.slice(0, 10);
    const from = addDays(input.occurred_on, -(db.log.get(v.id)?.expiry_days ?? LOOK_BACK_DAYS));
    return (
      v.employee_id === input.employee_id &&
      v.violation_code === input.violation_code &&
      v.status === 'APPROVED' &&
      notified !== undefined &&
      notified >= from &&
      notified <= input.occurred_on
    );
  }).length;
  const occurrence = Math.min(prior + 1, kind.penalties.length);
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

export function record(db: DisciplineDb, input: ViolationInput, from?: ViolationReport): Violation {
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
    investigation_notes: input.investigation_notes ?? null,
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
    // Told by HR (T-0327): it starts when he was told.
    statement_due_on: db.tellByTask ? null : addDays(db.today, STATEMENT_WINDOW_DAYS),
    statement: null,
    statement_submitted_at: null,
    acknowledged_at: null,
    objection_deadline: null,
    objection_id: null,
    objection_status: null,
    effective_amount: proposal.deduction_amount,
    // Art. 69: imposed at most 30 days after the investigation ends (backend T-0142).
    decision_due_on: db.tellByTask ? null : addDays(addDays(db.today, STATEMENT_WINDOW_DAYS), 30),
    tell_by_task: db.tellByTask,
    told_at: null,
    expires_on: null,
    monthly_base: money ? MOCK_BASIC : null,
    base_items: money ? ['BASIC'] : null,
  };
  db.violations.push(violation);
  db.log.set(violation.id, {
    number: db.log.size + 1,
    severity: input.severity ?? kind.severity ?? null,
    occurred_time: input.occurred_time ?? null,
    share: input.share_with_employee === true,
    reporter: from?.reported_by?.id ?? db.reporter,
    report_id: from?.id ?? null,
    expiry_days: db.expiryDays,
    nobody_to_tell: db.tellByTask && db.nobodyToTell,
  });
  db.events.set(violation.id, [event('RECORDED', violation.created_at), ...(db.tellByTask ? [] : [event('CHARGE_NOTIFIED', violation.created_at)])]);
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
    expires_on: approved ? addDays(notified, db.log.get(id)!.expiry_days) : null,
  });
  addEvent(db, id, event('DECIDED', at, approved ? 'APPROVED' : 'REJECTED'));
  if (approved) addEvent(db, id, event('DECISION_NOTIFIED', at));
  if (violation.expires_on && violation.expires_on < db.today) addEvent(db, id, event('EXPIRED', `${addDays(violation.expires_on, 1)}T00:00:00Z`));
}

/** HR has still to tell him, or never will. */
const untold = (v: Violation) => v.tell_by_task === true && !v.told_at;

/** HR told him (T-0327): an error code pair, or his days to answer run from today. */
export function tellMock(db: DisciplineDb, v: Violation): { status: number; field: string; code: string } | null {
  if (v.employee_id === db.me) return { status: 403, field: 'employee_id', code: 'OWN_VIOLATION_RECORD' };
  if (!v.tell_by_task) return { status: 409, field: 'status', code: 'NOT_TOLD_BY_HR' };
  if (v.told_at) return { status: 409, field: 'told_at', code: 'ALREADY_TOLD' };
  if (v.status !== 'PENDING_APPROVAL') return { status: 409, field: 'status', code: 'VIOLATION_NOT_PENDING' };
  if (v.discovered_on < addDays(db.today, -30)) return { status: 409, field: 'discovered_on', code: 'DISCOVERED_OVER_30_DAYS_AGO' };
  const due = addDays(db.today, STATEMENT_WINDOW_DAYS);
  Object.assign(v, { told_at: `${db.today}T08:30:00Z`, statement_due_on: due, decision_due_on: addDays(due, 30) });
  addEvent(db, v.id, event('CHARGE_NOTIFIED', v.told_at!));
  return null;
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

const refOf = (db: DisciplineDb, id: string | null) => {
  const found = db.people.employees.find((employee) => employee.id === id);
  return found ? { id: found.id, employee_code: found.employee_code, full_name_ar: found.full_name_ar, full_name_en: found.full_name_en } : null;
};

function logEntry(db: DisciplineDb, v: Violation): ViolationLogEntry {
  const facts = db.log.get(v.id)!;
  const exemption = db.exemptions.get(v.id);
  const owner = facts.report_id ?? v.id;
  return {
    id: v.id,
    number: facts.number,
    employee: refOf(db, v.employee_id)!,
    job_title_ar: 'محاسب',
    job_title_en: 'Accountant',
    violation_code: v.violation_code,
    violation_name_ar: v.violation_name_ar,
    violation_name_en: v.violation_name_en,
    category: db.types.find((candidate) => candidate.code === v.violation_code)?.category ?? null,
    severity: facts.severity,
    occurred_on: v.occurred_on,
    occurred_time: facts.occurred_time,
    created_at: v.created_at,
    reporter: refOf(db, facts.reporter),
    occurrence: v.occurrence,
    prior_count: v.prior_count,
    penalty: v.penalty,
    status: v.status,
    state: exemption || v.objection_status === 'ACCEPTED' ? 'EXEMPTED' : v.status === 'PENDING_APPROVAL' || v.objection_status === 'SUBMITTED' ? 'OPEN' : v.expires_on && v.expires_on < db.today ? 'EXPIRED' : 'CLOSED',
    telling: v.status === 'PENDING_APPROVAL' && untold(v) ? (facts.nobody_to_tell ? 'NOBODY_TO_TELL' : 'TO_TELL') : null,
    expires_on: exemption || v.objection_status === 'ACCEPTED' ? null : (v.expires_on ?? null),
    deduction_status: v.deduction_status,
    deduction_amount: v.deduction_amount,
    deducted_amount: v.deducted_amount,
    objection_status: v.objection_status,
    exempted_at: exemption?.exempted_at ?? null,
    attachment_count: fileCounts(db.files, 'discipline_violation', owner).file_count,
    attachment_owner_id: owner,
  };
}

/** The log with the filters and the order of the question; `counts` leaves the state out, like the server. */
function logOf(db: DisciplineDb, query: URLSearchParams) {
  const asked = (name: string) => query.get(name) ?? '';
  const q = asked('q').toLowerCase();
  const fits = db.violations
    .map((v) => logEntry(db, v))
    .filter(
      (e) =>
        (!q || [e.employee.full_name_ar, e.employee.full_name_en, e.employee.employee_code].some((text) => text.toLowerCase().includes(q)) || String(e.number) === q) &&
        (!asked('category') || e.category === asked('category')) &&
        (!asked('severity') || e.severity === asked('severity')) &&
        (!asked('employee_id') || e.employee.id === asked('employee_id')) &&
        (!asked('from') || e.occurred_on >= asked('from')) &&
        (!asked('to') || e.occurred_on <= asked('to')),
    );
  const rank = (code: string) => db.severities.find((one) => one.code === code)?.position ?? 0;
  const turn = asked('order') === 'ASC' ? 1 : -1;
  const compare: Record<string, (a: ViolationLogEntry, b: ViolationLogEntry) => number> = {
    OCCURRED_ON: (a, b) => a.occurred_on.localeCompare(b.occurred_on) * turn,
    NAME_AR: (a, b) => a.employee.full_name_ar.localeCompare(b.employee.full_name_ar, 'ar') * turn,
    NAME_EN: (a, b) => a.employee.full_name_en.localeCompare(b.employee.full_name_en) * turn,
    SEVERITY: (a, b) => (!a.severity || !b.severity ? Number(!a.severity) - Number(!b.severity) : (rank(a.severity) - rank(b.severity)) * turn),
  };
  const by = compare[asked('sort')];
  const sorted = fits.sort((a, b) => (by?.(a, b) ?? 0) || (a.number - b.number) * turn);
  const count = (state: string) => fits.filter((e) => e.state === state).length;
  const categories = [...new Set(fits.map((e) => e.category))];
  return {
    counts: { open: count('OPEN'), closed: count('CLOSED'), exempted: count('EXEMPTED'), expired: count('EXPIRED'), all: fits.length },
    by_category: categories.map((category) => ({ category, count: fits.filter((e) => e.category === category).length })).sort((a, b) => b.count - a.count),
    items: sorted.filter((e) => !asked('state') || e.state === asked('state')),
  };
}

/** What payroll has taken and no objection gave back. */
const takenOf = (db: DisciplineDb, v: Violation) => v.deducted_amount - (db.objections.find((o) => o.id === v.objection_id)?.refund_due ?? 0);

/** Exempts somebody (T-0299), in the order of the server's refusals; an error code pair or the exemption. */
export function exemptMock(db: DisciplineDb, v: Violation, input: ViolationExemptionInput): ViolationExemption | { status: number; field: string; code: string } {
  if (v.employee_id === db.me) return { status: 403, field: 'employee_id', code: 'OWN_VIOLATION_EXEMPTION' };
  if (db.exemptions.has(v.id)) return { status: 409, field: 'status', code: 'ALREADY_EXEMPTED' };
  if (v.status !== 'APPROVED') return { status: 409, field: 'status', code: 'NOT_APPROVED' };
  if (v.objection_status === 'SUBMITTED') return { status: 409, field: 'objection_id', code: 'OBJECTION_OPEN' };
  const reason = input.reason.trim();
  if (reason.length < 10 || reason.length > 300) return { status: 400, field: 'reason', code: 'INVALID_LENGTH' };
  const taken = takenOf(db, v);
  if (taken > 0 && !input.taken_money) return { status: 409, field: 'taken_money', code: 'REQUIRED' };
  if (taken === 0 && input.taken_money) return { status: 400, field: 'taken_money', code: 'NOT_ALLOWED' };
  const given_up = Math.max(0, v.effective_amount - v.deducted_amount);
  const exemption: ViolationExemption = {
    violation_id: v.id,
    reason,
    exempted_at: `${db.today}T10:30:00Z`,
    exempted_by: refOf(db, db.reporter),
    given_up_amount: given_up,
    taken_amount: taken,
    taken_money: taken > 0 ? input.taken_money! : null,
    refund_due: input.taken_money === 'REFUND' ? taken : 0,
    refunded_amount: 0,
    run_to_recalculate_id: v.deduction_status === 'IN_PAYROLL' ? v.payroll_run_id : null,
  };
  db.exemptions.set(v.id, exemption);
  v.exempted_at = exemption.exempted_at;
  if (given_up > 0) v.deduction_status = 'CANCELLED';
  addEvent(db, v.id, event('EXEMPTED', exemption.exempted_at, null, reason));
  return exemption;
}

/** A manager's report (T-0299): no violation yet, and the employee is told nothing. */
export function reportMock(db: DisciplineDb, input: ViolationReportInput, reporter: string | null = db.reporter): ViolationReport {
  const kind = db.types.find((candidate) => candidate.code === input.violation_code)!;
  const report: ViolationReport = {
    id: uuid('d4000000', ++db.seq),
    number: db.reports.length + 1,
    employee: refOf(db, input.employee_id)!,
    violation_code: kind.code,
    violation_name_ar: kind.name_ar,
    violation_name_en: kind.name_en,
    category: kind.category,
    severity: input.severity ?? kind.severity ?? null,
    occurred_on: input.occurred_on,
    occurred_time: input.occurred_time ?? null,
    description: input.description ?? '',
    status: 'PENDING',
    approval_request_id: null,
    reported_by: refOf(db, reporter),
    created_at: `${db.today}T07:30:00Z`,
    decided_at: null,
    violation_id: null,
    violation_number: null,
    attachment_count: 0,
    can_edit: false,
  };
  report.approval_request_id = db.openRequest?.(report) ?? uuid('d5000000', db.seq);
  db.reports.push(report);
  return report;
}

/** The path of a report ended: approved, it is recorded as a violation, and the employee is told now. */
export function closeReportMock(db: DisciplineDb, report: ViolationReport, status: 'APPROVED' | 'REJECTED' | 'CANCELLED'): void {
  Object.assign(report, { status, decided_at: `${db.today}T09:30:00Z`, can_edit: false });
  if (status !== 'APPROVED') return;
  const violation = record(
    db,
    { employee_id: report.employee.id, violation_code: report.violation_code, occurred_on: report.occurred_on, occurred_time: report.occurred_time, severity: report.severity, investigation_notes: report.description },
    report,
  );
  Object.assign(report, { violation_id: violation.id, violation_number: db.log.get(violation.id)!.number });
}

const canEdit = (db: DisciplineDb, report: ViolationReport) => report.status === 'PENDING' && report.reported_by?.id === db.reporter && (db.isReturned?.(report) ?? report.can_edit);

const reportView = (db: DisciplineDb, report: ViolationReport): ViolationReport => ({
  ...report,
  severity_name_ar: db.severities.find((one) => one.code === report.severity)?.name_ar ?? null,
  severity_name_en: db.severities.find((one) => one.code === report.severity)?.name_en ?? null,
  can_edit: canEdit(db, report),
  attachment_count: fileCounts(db.files, 'discipline_violation', report.id).file_count,
});

/** Who may open, add and remove the files of a violation or a report, as the server answers. */
export function linkDisciplineFiles(db: DisciplineDb, files: FilesDb): void {
  db.files = files;
  files.modules.discipline_violation = (id, action) => {
    const violation = db.violations.find((v) => v.id === id || db.log.get(v.id)?.report_id === id);
    const report = db.reports.find((candidate) => candidate.id === id);
    if (!violation && !report) return { status: 404 };
    if (action === 'open') return null;
    const closed = { status: 409, field: 'owner_id', code: 'VIOLATION_CLOSED' } as const;
    if (!violation) return canEdit(db, report!) ? null : closed;
    if (violation.employee_id === db.me) return { status: 403 };
    const open = violation.status === 'PENDING_APPROVAL' || (action !== 'remove' && violation.status === 'APPROVED' && !db.exemptions.has(violation.id));
    return open ? null : closed;
  };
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
    log: new Map(),
    exemptions: new Map(),
    reports: [],
    me: null,
    reporter: people.employees[3]?.id ?? null,
    mayExempt: true,
    violations: [],
    objections: [],
    events: new Map(),
    severities: [
      { code: 'LOW', name_ar: 'منخفضة', name_en: 'Low', position: 10, active: true },
      { code: 'MEDIUM', name_ar: 'متوسطة', name_en: 'Medium', position: 20, active: true },
      { code: 'HIGH', name_ar: 'عالية', name_en: 'High', position: 30, active: true },
    ],
    expiryDays: LOOK_BACK_DAYS,
    tellByTask: false,
    nobodyToTell: false,
    categories: [
      { code: 'WORK_HOURS', name_ar: 'مواعيد العمل', name_en: 'Working hours' },
      { code: 'WORK_ORGANISATION', name_ar: 'تنظيم العمل', name_en: 'Work organisation' },
      { code: 'BEHAVIOUR', name_ar: 'سلوك العامل', name_en: 'Conduct' },
    ],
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

/** He finds nothing of what nobody told him. */
export const violationsOf = (db: DisciplineDb, employeeId: string) => db.violations.filter((v) => v.employee_id === employeeId && !untold(v));

/** One violation as the employee sees it (T-0131 / T-0142): no investigation notes, warnings or HR links. */
export function toMyViolation(db: DisciplineDb, v: Violation): MyViolation {
  const mine: Record<string, unknown> = { ...v };
  for (const hrOnly of ['investigation_notes', 'warnings', 'approval_request_id', 'payroll_run_id', 'decision_due_on', 'waived_at', 'waive_reason', 'tell_by_task', 'told_at', 'monthly_base', 'base_items']) delete mine[hrOnly];
  const facts = db.log.get(v.id)!;
  const exemption = db.exemptions.get(v.id);
  const objection = db.objections.find((candidate) => candidate.id === v.objection_id);
  Object.assign(mine, {
    number: facts.number,
    occurred_time: facts.occurred_time,
    exempted_at: exemption?.exempted_at ?? null,
    shared_reason: facts.share ? v.investigation_notes : null,
    attachment_owner_id: facts.share ? (facts.report_id ?? v.id) : null,
    refund_due: (exemption?.refund_due ?? 0) + (objection?.refund_due ?? 0),
    refunded_amount: (exemption?.refunded_amount ?? 0) + (objection?.refunded_amount ?? 0),
  } satisfies Partial<MyViolation>);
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
    http.get('*/v1/discipline/violation-types', ({ request }) => {
      const employee = new URL(request.url).searchParams.get('employee_id');
      const applies = (kind: ViolationType) => !kind.applies_to?.exclude?.includes(employee!) ;
      return HttpResponse.json({ items: employee ? db.types.filter((kind) => kind.active && applies(kind)) : db.types });
    }),
    http.delete('*/v1/discipline/violation-types/:code', ({ params }) => {
      const code = String(params.code);
      const kind = db.types.find((candidate) => candidate.code === code);
      if (!kind) return error(404, 'NOT_FOUND');
      const refused = kind.source === 'LAW' ? 'NOT_A_COMPANY_RULE' : [...db.violations, ...db.reports].some((one) => one.violation_code === code) ? 'IN_USE' : null;
      if (refused) return error(409, 'CONFLICT', [{ field: 'violation_code', code: refused }]);
      db.types.splice(db.types.indexOf(kind), 1);
      return new HttpResponse(null, { status: 204 });
    }),
    http.post('*/v1/discipline/violation-types/:code/reset', async ({ params, request }) => {
      const index = db.types.findIndex((candidate) => candidate.code === String(params.code));
      const kind = db.types[index];
      if (!kind) return error(404, 'NOT_FOUND');
      if (kind.source !== 'LAW') return error(409, 'CONFLICT', [{ field: 'violation_code', code: 'NOT_A_LAW_RULE' }]);
      const { occurrence } = (await request.json()) as { occurrence?: number | null };
      const law = kind.law_penalties ?? [];
      if (occurrence && !law[occurrence - 1]) return error(400, 'VALIDATION_FAILED', [{ field: 'occurrence', code: 'OUT_OF_RANGE' }]);
      const penalties = occurrence ? kind.penalties.map((penalty, at) => (at === occurrence - 1 ? law[at]! : penalty)) : law;
      db.types[index] = withSources({ ...kind, penalties });
      return HttpResponse.json(db.types[index]);
    }),
    http.post('*/v1/discipline/violation-types', async ({ request }) => {
      const input = (await request.json()) as ViolationTypeInput;
      if (!db.categories.some(({ code }) => code === input.category)) return error(400, 'VALIDATION_FAILED', [{ field: 'category', code: 'NOT_FOUND' }]);
      if (db.types.some((candidate) => candidate.code === input.code)) return error(409, 'CONFLICT', [{ field: 'code', code: 'DUPLICATE' }]);
      const created = withSources({
        ...type(db.types.length + 1, input.code, input.category, input.name_ar, input.name_en, input.penalties),
        active: input.active,
        source: 'OWN',
        law_penalties: [],
        severity: input.severity ?? null,
        attachments_required: input.attachments_required ?? false,
        reason_required: input.reason_required ?? true,
        applies_to: input.applies_to ?? {},
      });
      db.types.push(created);
      return HttpResponse.json(created, { status: 201 });
    }),
    http.put('*/v1/discipline/violation-types/:code/active', async ({ params, request }) => {
      const existing = db.types.find((candidate) => candidate.code === String(params.code));
      if (!existing) return error(404, 'NOT_FOUND');
      existing.active = ((await request.json()) as { active: boolean }).active;
      return HttpResponse.json(existing);
    }),
    http.put('*/v1/discipline/violation-types/:code', async ({ params, request }) => {
      const existing = db.types.find((candidate) => candidate.code === String(params.code));
      if (!existing) return error(404, 'NOT_FOUND');
      const input = (await request.json()) as ViolationTypeUpdate;
      if (input.category !== existing.category && !db.categories.some(({ code }) => code === input.category)) return error(400, 'VALIDATION_FAILED', [{ field: 'category', code: 'NOT_FOUND' }]);
      if (input.penalties.length < 1 || input.penalties.length > 10) return error(400, 'VALIDATION_FAILED', [{ field: 'penalties', code: 'OUT_OF_RANGE' }]);
      // What is left out stays; null takes only a severity away.
      const stated = Object.fromEntries(Object.entries(input).filter(([key, value]) => value !== undefined && (value !== null || key === 'severity')));
      Object.assign(existing, withSources({ ...existing, ...stated, needs_verification: false, updated_at: T0 }));
      return HttpResponse.json(existing);
    }),
    http.get('*/v1/discipline/categories', () => HttpResponse.json({ items: db.categories })),
    http.post('*/v1/discipline/categories', async ({ request }) => {
      const { code: named, name_ar, name_en } = (await request.json()) as ViolationCategoryInput;
      const code = named ?? `CATEGORY_${++db.seq}`;
      if (db.categories.some((one) => one.code === code)) return error(409, 'CONFLICT', [{ field: 'code', code: 'DUPLICATE' }]);
      const created = { code, name_ar, name_en };
      db.categories.push(created);
      return HttpResponse.json(created, { status: 201 });
    }),
    http.put('*/v1/discipline/categories/:code', async ({ params, request }) => {
      const one = db.categories.find(({ code }) => code === params.code);
      if (!one) return error(404, 'NOT_FOUND');
      return HttpResponse.json(Object.assign(one, (await request.json()) as object));
    }),
    http.delete('*/v1/discipline/categories/:code', ({ params }) => {
      if (db.types.some(({ category }) => category === params.code)) return error(409, 'CONFLICT', [{ field: 'category_code', code: 'IN_USE' }]);
      db.categories = db.categories.filter(({ code }) => code !== params.code);
      return new HttpResponse(null, { status: 204 });
    }),
    http.get('*/v1/discipline/severities', () => HttpResponse.json({ items: [...db.severities].sort((a, b) => a.position - b.position) })),
    http.post('*/v1/discipline/severities', async ({ request }) => {
      const { code: named, name_ar, name_en } = (await request.json()) as { code?: string; name_ar: string; name_en: string };
      const code = named ?? `SEVERITY_${++db.seq}`;
      if (db.severities.some((one) => one.code === code)) return error(409, 'CONFLICT', [{ field: 'code', code: 'DUPLICATE' }]);
      const created = { code, name_ar, name_en, position: Math.max(0, ...db.severities.map(({ position }) => position)) + 10, active: true };
      db.severities.push(created);
      return HttpResponse.json(created, { status: 201 });
    }),
    http.put('*/v1/discipline/severities/:code', async ({ params, request }) => {
      const one = db.severities.find(({ code }) => code === params.code);
      if (!one) return error(404, 'NOT_FOUND');
      return HttpResponse.json(Object.assign(one, (await request.json()) as object));
    }),
    http.post('*/v1/discipline/violations/:id/told', ({ params }) => {
      const violation = db.violations.find((candidate) => candidate.id === String(params.id));
      if (!violation) return error(404, 'NOT_FOUND');
      const refused = tellMock(db, violation);
      if (refused) return error(refused.status, refused.status === 403 ? 'FORBIDDEN' : 'CONFLICT', [refused]);
      return HttpResponse.json(violation);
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
      const ids = input.attachment_file_ids ?? [];
      if (db.types.find((candidate) => candidate.code === input.violation_code)?.attachments_required && ids.length === 0)
        return error(400, 'VALIDATION_FAILED', [{ field: 'attachment_file_ids', code: 'REQUIRED' }]);
      if (db.types.find((candidate) => candidate.code === input.violation_code)?.reason_required && !input.investigation_notes?.trim())
        return error(400, 'VALIDATION_FAILED', [{ field: 'investigation_notes', code: 'REQUIRED' }]);
      const violation = record(db, input);
      if (db.files) takeFiles(db.files, 'discipline_violation', violation.id, ids);
      return HttpResponse.json(violation, { status: 201 });
    }),
    http.get('*/v1/discipline/log', ({ request }) => {
      const query = new URL(request.url).searchParams;
      const { items, counts, by_category } = logOf(db, query);
      const start = Number(query.get('cursor') ?? 0);
      const end = start + Number(query.get('limit') ?? 50);
      const more = end < items.length;
      return HttpResponse.json({ items: items.slice(start, end), counts, by_category, total: items.length, page: { has_more: more, next_cursor: more ? String(end) : null } });
    }),
    http.get('*/v1/discipline/log/:id', ({ params, request }) => {
      const violation = db.violations.find((candidate) => candidate.id === String(params.id));
      if (!violation) return error(404, 'NOT_FOUND');
      const { items } = logOf(db, new URL(request.url).searchParams);
      const at = items.findIndex((entry) => entry.id === violation.id);
      const facts = db.log.get(violation.id)!;
      const exemptable = db.mayExempt && violation.employee_id !== db.me && violation.status === 'APPROVED' && !['SUBMITTED', 'ACCEPTED'].includes(violation.objection_status ?? '') && !db.exemptions.has(violation.id);
      const detail: ViolationLogDetail = {
        entry: logEntry(db, violation),
        position: at < 0 ? null : { number: at + 1, total: items.length, previous_id: items[at - 1]?.id ?? null, next_id: items[at + 1]?.id ?? null },
        exemption: db.exemptions.get(violation.id) ?? null,
        shared_with_employee: facts.share,
        report_id: facts.report_id,
        can_tell: violation.status === 'PENDING_APPROVAL' && untold(violation) && violation.employee_id !== db.me && !db.readsOnly,
        can_exempt: exemptable,
        exempt_taken_amount: exemptable ? takenOf(db, violation) : 0,
      };
      return HttpResponse.json(detail);
    }),
    http.post('*/v1/discipline/violations/:id/exemption', async ({ params, request }) => {
      const violation = db.violations.find((candidate) => candidate.id === String(params.id));
      if (!violation) return error(404, 'NOT_FOUND');
      const answer = exemptMock(db, violation, (await request.json()) as ViolationExemptionInput);
      if ('code' in answer) return error(answer.status, answer.status === 403 ? 'FORBIDDEN' : answer.status === 409 ? 'CONFLICT' : 'VALIDATION_FAILED', [{ field: answer.field, code: answer.code }]);
      return HttpResponse.json(answer, { status: 201 });
    }),
    http.get('*/v1/discipline/reports', ({ request }) => {
      const query = new URL(request.url).searchParams;
      const items = [...db.reports]
        .reverse()
        .filter(
          (report) =>
            (!query.get('status') || report.status === query.get('status')) &&
            (!query.get('employee_id') || report.employee.id === query.get('employee_id')) &&
            (query.get('mine') !== 'true' || report.reported_by?.id === db.reporter),
        );
      return HttpResponse.json({ items: items.map((report) => reportView(db, report)), page: { has_more: false, next_cursor: null } });
    }),
    http.post('*/v1/discipline/reports', async ({ request }) => {
      const input = (await request.json()) as ViolationReportInput;
      const refused = (field: string, code: string) => error(400, 'VALIDATION_FAILED', [{ field, code }]);
      if (input.employee_id === db.me) return refused('employee_id', 'OWN_VIOLATION_RECORD');
      const kind = db.types.find((candidate) => candidate.code === input.violation_code);
      if (!kind) return refused('violation_code', 'UNKNOWN');
      if (!kind.active) return refused('violation_code', 'INACTIVE');
      if (input.occurred_on > db.today) return refused('occurred_on', 'IN_THE_FUTURE');
      if (input.occurred_on < addDays(db.today, -30)) return refused('occurred_on', 'TOO_FAR_BACK');
      const ids = input.attachment_file_ids ?? [];
      if (kind.attachments_required && ids.length === 0) return refused('attachment_file_ids', 'REQUIRED');
      if (kind.reason_required && !input.description?.trim()) return refused('description', 'REQUIRED');
      const report = reportMock(db, input);
      if (db.files) takeFiles(db.files, 'discipline_violation', report.id, ids);
      return HttpResponse.json(reportView(db, report), { status: 201 });
    }),
    http.get('*/v1/discipline/reports/:id', ({ params }) => {
      const report = db.reports.find((candidate) => candidate.id === String(params.id));
      return report ? HttpResponse.json(reportView(db, report)) : error(404, 'NOT_FOUND');
    }),
    http.put('*/v1/discipline/reports/:id', async ({ params, request }) => {
      const report = db.reports.find((candidate) => candidate.id === String(params.id));
      if (!report) return error(404, 'NOT_FOUND');
      if (!canEdit(db, report)) return error(409, 'CONFLICT', [{ field: 'status', code: 'NOT_RETURNED' }]);
      const input = (await request.json()) as ViolationReportUpdate;
      Object.assign(report, { occurred_on: input.occurred_on, occurred_time: input.occurred_time ?? null, description: input.description ?? '' });
      return HttpResponse.json(reportView(db, report));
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
