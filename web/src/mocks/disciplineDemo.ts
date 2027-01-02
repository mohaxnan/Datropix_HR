import { addDays } from '@datropix/date-utils';
import { asApiObject } from '@/modules/approvals/approvalsTypes';
import type { ViolationReport } from '@/modules/discipline/disciplineTypes';
import { type ApprovalsDb, addReportType, submitMockRequest } from './approvalsHandlers';
import { type DisciplineDb, closeReportMock, decideViolation, exemptMock, linkDisciplineFiles, record, reportMock } from './disciplineHandlers';
import { type FilesDb, seedFile } from './filesHandlers';

/** For the demo: a log with every state, severity, files and an exemption (T-0299). Synthetic people only. */
export function seedDisciplineDemo(db: DisciplineDb, files: FilesDb): void {
  linkDisciplineFiles(db, files);
  const back = (days: number) => addDays(db.today, -days);
  const staff = db.people.employees;
  // A rule the company changed, with more steps than the law's, and one that asks for proof.
  const late = db.types[0]!;
  Object.assign(late, {
    severity: 'LOW',
    penalties: [...late.penalties, { kind: 'DEDUCTION', deduction_bp: 3_000, suspension_days: null }, { kind: 'SUSPENSION', deduction_bp: null, suspension_days: 1 }],
    step_sources: ['LAW', 'LAW', 'LAW', 'LAW', 'OWN', 'OWN'],
  });
  Object.assign(db.types[2]!, { severity: 'MEDIUM', attachments_required: true });
  Object.assign(db.types[3]!, { severity: 'HIGH' });

  const add = (at: number, code: string, days: number, time: string | null, notes: string, share = false) =>
    record(db, {
      employee_id: staff[at]!.id,
      violation_code: code,
      occurred_on: back(days),
      occurred_time: time,
      severity: null,
      investigation_notes: notes,
      share_with_employee: share,
    });

  const smoking = add(4, 'smoking_in_banned_area', 48, '13:20', 'شوهد يدخن قرب المستودع، وأقر بذلك.', true);
  decideViolation(db, smoking.id, true, back(40));
  seedFile(files, 'discipline_violation', smoking.id, { name: 'warehouse-photo.pdf' });
  const absent = add(5, 'absence_one_day', 44, null, 'غياب يوم دون إشعار.');
  decideViolation(db, absent.id, true, back(36));
  exemptMock(db, absent, { reason: 'قدّم تقريرًا طبيًا معتمدًا بعد صدور القرار.' });
  const second = add(6, 'absence_one_day', 20, null, 'غياب يوم، وذكر أن السبب ظرف عائلي.');
  decideViolation(db, second.id, false, back(12));
  const early = add(7, 'late_up_to_15_min', 9, '08:14', 'تأخر 14 دقيقة.');
  decideViolation(db, early.id, true, back(4));
  // Taken by payroll: an exemption has to say what becomes of the money.
  const taken = add(9, 'absence_one_day', 32, null, 'غياب يوم دون عذر مقبول.');
  decideViolation(db, taken.id, true, back(24));
  Object.assign(taken, { deduction_status: 'DEDUCTED', deducted_amount: taken.deduction_amount, deducted_at: `${back(15)}T12:00:00Z` });
  // Told of its penalty so long ago that it no longer counts.
  const expired = add(10, 'late_up_to_15_min', 215, '08:09', 'تأخر 9 دقائق.');
  expired.created_at = `${back(214)}T07:00:00Z`;
  decideViolation(db, expired.id, true, back(205));
  // The company lets HR tell the employee: one has its task, for the other nobody gets one (T-0327).
  db.tellByTask = true;
  add(11, 'late_up_to_15_min', 2, '08:13', 'تأخر 13 دقيقة.');
  db.nobodyToTell = true;
  add(12, 'absence_one_day', 24, null, 'غياب يوم دون إشعار.').discovered_on = back(23);
  Object.assign(db, { tellByTask: false, nobodyToTell: false });
  const pending = add(8, 'smoking_in_banned_area', 3, '10:05', 'شوهد يدخن في الممر.');
  seedFile(files, 'discipline_violation', pending.id, { name: 'guard-note.pdf' });
  seedFile(files, 'discipline_violation', pending.id, { name: 'corridor.png' });
}

/** Each report has its request; approving that records the violation (T-0299). */
export function linkReportRequests(db: DisciplineDb, approvals: ApprovalsDb): void {
  addReportType(approvals);
  const requestOf = (report: ViolationReport) => approvals.requests.find((request) => request.id === report.approval_request_id);
  db.openRequest = (report) => {
    const facts = { violation_code: report.violation_code, ...(report.severity ? { severity: report.severity } : {}) };
    return submitMockRequest(approvals, approvals.me, { request_type_code: 'violation_report', subject_ref: report.employee.id, entity_ref: report.id, facts: asApiObject(facts) }, new Date().toISOString()).id;
  };
  db.isReturned = (report) => requestOf(report)?.status === 'RETURNED';
  const before = approvals.onClosed;
  approvals.onClosed = (request) => {
    before?.(request);
    const report = request.request_type_code === 'violation_report' ? db.reports.find((candidate) => candidate.id === request.entity_ref) : undefined;
    if (report && (request.status === 'APPROVED' || request.status === 'REJECTED' || request.status === 'CANCELLED')) closeReportMock(db, report, request.status);
  };
}

/** For the demo: a report that waits, one returned to me, one that became a violation and one that was rejected. */
export function seedReports(db: DisciplineDb, approvals: ApprovalsDb, files: FilesDb): void {
  linkReportRequests(db, approvals);
  const staff = db.people.employees;
  const report = (at: number, code: string, days: number, description: string) =>
    reportMock(db, { employee_id: staff[at]!.id, violation_code: code, occurred_on: addDays(db.today, -days), description });
  const end = (one: ViolationReport, status: 'APPROVED' | 'REJECTED' | 'RETURNED') => {
    const request = approvals.requests.find((candidate) => candidate.id === one.approval_request_id)!;
    Object.assign(request, { status, assignee: null, assignee_membership_id: null, assignee_role_code: null, step_due_at: null, ...(status === 'RETURNED' ? {} : { current_step: null, decided_at: new Date().toISOString() }) });
    if (status !== 'RETURNED') closeReportMock(db, one, status);
  };
  end(report(9, 'smoking_in_banned_area', 14, 'شوهد يدخن عند باب المستودع.'), 'APPROVED');
  end(report(10, 'late_up_to_15_min', 10, 'تأخر عن اجتماع الصباح.'), 'REJECTED');
  end(report(11, 'absence_one_day', 6, 'لم يحضر يوم الأحد ولم يتصل.'), 'RETURNED');
  const waiting = report(12, 'smoking_in_banned_area', 2, 'شوهد يدخن في غرفة الاجتماعات.');
  seedFile(files, 'discipline_violation', waiting.id, { name: 'meeting-room.pdf' });
}
