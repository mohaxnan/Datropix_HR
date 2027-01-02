import { addDays } from '@datropix/date-utils';
import { type DisciplineDb, decideViolation, exemptMock, linkDisciplineFiles, record } from './disciplineHandlers';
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
  const pending = add(8, 'smoking_in_banned_area', 3, '10:05', 'شوهد يدخن في الممر.');
  seedFile(files, 'discipline_violation', pending.id, { name: 'guard-note.pdf' });
  seedFile(files, 'discipline_violation', pending.id, { name: 'corridor.png' });
}
