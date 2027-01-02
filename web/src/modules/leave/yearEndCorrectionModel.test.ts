import { describe, expect, it } from 'vitest';
import { yearEndLine } from '@/mocks/leaveBalanceYearHandlers';
import type { LeaveYearEndCorrectionInput, LeaveYearEndLine } from './leaveTypes';
import { correctionFieldErrors, correctedBefore, correctionRefusal, isCorrectable, lapsedOf, laterYearEnds, standingOf, validateCorrection, wasWritten } from './yearEndCorrectionModel';

const line = yearEndLine('2026-09-15', 34, 'CARRY_UP_TO', 30);
const correction = (lapsed: number, reason: string, by: string | null = 'hr'): LeaveYearEndLine['corrections'][number] => ({
  lapsed_x100: lapsed * 100,
  kept_x100: 3400 - lapsed * 100,
  reason,
  corrected_by_membership_id: by,
  leave_request_id: null,
  corrected_at: '2026-10-01T09:00:00Z',
});
const failure = (field: string, code: string) => ({ kind: 'error' as const, code: 'VALIDATION_FAILED', requestId: null, details: [{ field, code }] });

describe('a corrected year end (T-0252)', () => {
  it('reads the newest correction, else the line', () => {
    expect(standingOf(line)).toEqual({ kept_x100: 3000, lapsed_x100: 400, corrected: false });
    expect(standingOf({ ...line, corrections: [correction(1, 'b'), correction(2, 'a')] })).toEqual({ kept_x100: 3300, lapsed_x100: 100, corrected: true });
  });

  it('has nothing to correct without held days', () => {
    expect(isCorrectable(line)).toBe(true);
    expect(isCorrectable({ ...line, held_x100: 0 })).toBe(false);
    expect(isCorrectable({ ...line, held_x100: -200 })).toBe(false);
  });

  it('names the later year ends of the same type only', () => {
    const later = yearEndLine('2027-09-15', 20, 'CARRY_ALL');
    expect(laterYearEnds([later, line], line)).toEqual(['2027-09-15']);
    expect(laterYearEnds([later, line], later)).toEqual([]);
    expect(laterYearEnds([{ ...later, leave_type_code: 'OTHER' }, line], line)).toEqual([]);
  });

  it('a line is outdated by an earlier year end corrected after it was written, and by nothing else', () => {
    const at = (corrected_at: string) => ({ ...line, corrections: [{ ...correction(0, 'a'), corrected_at }] });
    const later = yearEndLine('2027-09-15', 20, 'RESET');
    expect(correctedBefore([later, at('2027-10-01T09:00:00Z')], later)).toEqual(['2026-09-15']);
    // Written after that correction: the job counted with it.
    expect(correctedBefore([later, at('2026-10-01T09:00:00Z')], later)).toEqual([]);
    expect(correctedBefore([later, line], later)).toEqual([]);
    expect(correctedBefore([later, { ...at('2027-10-01T09:00:00Z'), leave_type_code: 'OTHER' }], later)).toEqual([]);
    const corrected = at('2027-10-01T09:00:00Z');
    expect(correctedBefore([later, corrected], corrected)).toEqual([]);
  });

  it.each([
    ['0', 0],
    ['34', 3400],
    ['2.5', 250],
    ['٣', 300],
    ['34.01', null],
    ['-1', null],
    ['1.234', null],
    ['', null],
  ])('takes %s as %s', (typed, x100) => {
    expect(lapsedOf(line, { lapsed: typed })).toBe(x100);
  });

  it('names what is wrong before sending', () => {
    expect(validateCorrection(line, { lapsed: '0', reason: 'Agreed' })).toEqual({});
    expect(validateCorrection(line, { lapsed: ' ', reason: 'ab' })).toEqual({ lapsed: 'yearFix.error.DAYS_REQUIRED', reason: 'yearFix.error.REASON' });
    expect(validateCorrection(line, { lapsed: 'x', reason: 'Agreed' })).toEqual({ lapsed: 'adjust.daysInvalid' });
    expect(validateCorrection(line, { lapsed: '35', reason: 'Agreed' })).toEqual({ lapsed: 'yearFix.error.DAYS_RANGE' });
    expect(validateCorrection(line, { lapsed: '4', reason: 'x'.repeat(301) })).toEqual({ lapsed: 'yearFix.error.SAME', reason: 'yearFix.error.REASON' });
  });

  it('puts the refusals of the server where they belong', () => {
    expect(correctionFieldErrors(failure('lapsed_x100', 'OUT_OF_RANGE'))).toEqual({ lapsed: 'yearFix.error.DAYS_RANGE' });
    expect(correctionFieldErrors(failure('reason', 'INVALID_VALUE'))).toEqual({ reason: 'yearFix.error.REASON' });
    expect(correctionRefusal(failure('employee_id', 'OWN_BALANCE_YEAR'))).toBe('yearFix.refusal.OWN');
    expect(correctionRefusal(failure('year_end', 'NOT_FOUND'))).toBe('yearFix.refusal.LINE_NOT_FOUND');
    expect(correctionRefusal(failure('other', 'X'))).toBeNull();
  });

  it('finds what was sent only among the corrections added since', () => {
    const input: LeaveYearEndCorrectionInput = { leave_type_code: line.leave_type_code, year_end: line.year_end, lapsed_x100: 100, reason: 'Agreed' };
    const view = (corrections: LeaveYearEndLine['corrections']) => ({
      employee_id: 'e',
      company: { kind: 'CALENDAR' as const },
      own: null,
      year_start: '2026-09-15',
      next_year_start: '2027-09-15',
      lines: [{ ...line, corrections }],
    });
    expect(wasWritten(view([correction(1, 'Agreed')]), line, input)).toBe(true);
    expect(wasWritten(view([correction(1, 'Agreed', null)]), line, input)).toBe(false);
    expect(wasWritten(view([correction(2, 'Agreed')]), line, input)).toBe(false);
    const known = { ...line, corrections: [correction(1, 'Agreed')] };
    expect(wasWritten(view(known.corrections), known, input)).toBe(false);
  });
});
