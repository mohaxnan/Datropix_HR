import { describe, expect, it } from 'vitest';
import { EMPTY_EXIT, type ExitCase, type ExitValues, INITIATORS, REASONS, detailErrors, isSameCase, lawNotice, reasonsOf, serverErrors, toInput, typeErrors } from './exitModel';

const TODAY = '2027-01-02';
const values = (patch: Partial<ExitValues>): ExitValues => ({ ...EMPTY_EXIT, employee_id: 'e1', initiated_by: 'EMPLOYEE', legal_reason: 'RESIGNATION', resignation_submitted_on: '2026-12-31', notice_date: '2026-12-31', last_working_day: '2027-01-30', ...patch });
const wrong = (patch: Partial<ExitValues>, hired: string | null = null) => detailErrors(values(patch), TODAY, hired);

describe('the exit case form (T-0290 W6)', () => {
  it('offers every reason of the server, each under who may end it', () => {
    expect(new Set(INITIATORS.flatMap(reasonsOf)).size).toBe(13);
    expect(reasonsOf('EMPLOYEE')).toEqual(['RESIGNATION', 'RESIGNATION_FULL_AWARD', 'EMPLOYEE_LEAVES_ART_81', 'PROBATION']);
    expect(reasonsOf('BOTH')).toEqual(['MUTUAL_AGREEMENT']);
    expect([lawNotice('RESIGNATION'), lawNotice('EMPLOYER_WITH_NOTICE'), lawNotice('MUTUAL_AGREEMENT'), lawNotice('DISMISSAL_ART_80')]).toEqual([30, 60, 0, null]);
    expect(Object.values(REASONS).every(({ by }) => by.length > 0)).toBe(true);
  });

  it('asks for the employee, who ended it and the reason first', () => {
    expect(Object.keys(typeErrors(EMPTY_EXIT))).toEqual(['employee_id', 'initiated_by', 'legal_reason']);
  });

  it('checks the days as the server does', () => {
    expect(wrong({})).toEqual({});
    expect(wrong({ last_working_day: '2026-12-30' }).last_working_day).toBe('exit.error.BEFORE_NOTICE_DATE');
    expect(wrong({ last_working_day: '2027-01-30' }, '2027-02-01').last_working_day).toBe('calc.error.beforeHire');
    expect(wrong({ resignation_submitted_on: '2027-01-03' }).resignation_submitted_on).toBe('exit.error.FUTURE_DATE');
    expect(wrong({ resignation_submitted_on: '' }).resignation_submitted_on).toBe('form.required');
    expect(wrong({ deferred_until: '2027-03-01', deferral_reason: 'A project that must be handed over' })).toEqual({});
    expect(wrong({ deferred_until: '2027-03-02', deferral_reason: 'A project that must be handed over' }).deferred_until).toBe('exit.error.DEFERRAL_TOO_LONG');
    expect(wrong({ deferred_until: '2026-12-31', deferral_reason: 'short' })).toEqual({ deferred_until: 'exit.error.BEFORE_SUBMISSION', deferral_reason: 'exit.error.TOO_SHORT' });
    expect(wrong({ notice_days: '29' }).notice_days).toBe('exit.error.SHORTER_THAN_LAW');
    expect(wrong({ notice_days: '366' }).notice_days).toBe('exit.error.OUT_OF_RANGE');
    expect(wrong({ legal_reason: 'RESIGNATION_FULL_AWARD', art87_case: 'BIRTH' }).art87_date).toBe('form.required');
  });

  it('sends only what the reason takes; words typed for another reason stay out', () => {
    const input = toInput(values({ initiated_by: 'EMPLOYER', legal_reason: 'DISMISSAL_ART_80', notice_days: '90', consent_on: '2026-12-31', art87_case: 'BIRTH', objection_heard_on: '2026-12-30', internal_reason: '  note ' }));
    expect(input).toMatchObject({ notice_days: null, resignation_submitted_on: null, consent_on: null, art87_case: null, objection_heard_on: '2026-12-30', internal_reason: 'note', rehire_eligible: null, takeover_employee_id: null });
  });

  it('knows its own case again after a lost answer', () => {
    const sent = toInput(values({}))!;
    const found = { ...sent, internal_reason: null, status: 'DRAFT' } as unknown as ExitCase;
    expect(isSameCase(found, sent)).toBe(true);
    expect(isSameCase({ ...found, last_working_day: '2027-02-01' }, sent)).toBe(false);
  });

  it('puts the words of the server under their field', () => {
    const failure = { kind: 'error' as const, code: 'VALIDATION_FAILED', requestId: null, details: [{ field: 'notice_days', code: 'NOT_FOR_REASON' }, { field: 'art87_date', code: 'OUTSIDE_WINDOW' }, { field: 'consent_on', code: 'NEW_CODE' }, { field: 'other', code: 'X' }] };
    expect(serverErrors(failure)).toEqual({ notice_days: 'exit.error.NO_NOTICE', art87_date: 'exit.error.OUTSIDE_WINDOW', consent_on: 'form.invalid' });
    expect(serverErrors({ ...failure, code: 'CONFLICT' })).toEqual({});
  });
});
