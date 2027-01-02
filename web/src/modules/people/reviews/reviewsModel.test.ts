import { describe, expect, it } from 'vitest';
import type { ApiFailure } from '@/lib/apiResult';
import { TYPED_HUNDREDTHS } from '@/test/typedNumbers';
import type { Contract } from '../peopleTypes';
import type { ReviewRow } from './reviewsApi';
import {
  addMonthsClamped,
  decisionRefusal,
  decisionsFor,
  defaultLastDay,
  defaultRenewalEnd,
  emptyDecision,
  endTermsRefusal,
  endTermsValues,
  endingHidden,
  filterCounts,
  filterRows,
  firstPeriodOf,
  lastDayCap,
  nextPeriodPreview,
  notRenewEarly,
  toDecisionInput,
  toEndTerms,
  validateDecision,
  validateEndTerms,
} from './reviewsModel';

const TODAY = '2026-12-26';

function row(over: Partial<ReviewRow> = {}): ReviewRow {
  return {
    employee_id: 'e1',
    employee_code: 'E1',
    full_name_ar: 'أ',
    full_name_en: 'A',
    saudi: true,
    contract_id: 'c1',
    contract_type: 'INDEFINITE',
    contract_start_date: '2026-03-01',
    subject: 'PROBATION_END',
    stage: 0,
    due_date: '2026-05-29',
    plain_due_date: '2026-05-29',
    moved_days: [],
    days_left: 10,
    late: false,
    legal_effect: null,
    legal_rule: null,
    may_become_open_ended: false,
    renewal_no: 0,
    offered: ['CONFIRM', 'EXTEND', 'END'],
    opinion: null,
    ...over,
  };
}

const CONTRACT: Contract = {
  id: 'c1',
  employee_id: 'e1',
  contract_type: 'FIXED',
  start_date: '2025-01-01',
  end_date: '2026-12-31',
  probation_end_date: null,
  weekly_hours: 48,
  basic_salary: 900000,
  housing_allowance: 225000,
  other_allowances: 50000,
  total_salary: 1175000,
  created_at: '2025-01-01T00:00:00Z',
  updated_at: '2025-01-01T00:00:00Z',
};

const failure = (code: string, details: Array<{ field: string; code: string }>): ApiFailure => ({ kind: 'error', code, requestId: null, details });

describe('dates', () => {
  it('adds months like chrono: the last day of a shorter month', () => {
    expect(addMonthsClamped('2027-01-31', 1)).toBe('2027-02-28');
    expect(addMonthsClamped('2026-11-15', 14)).toBe('2028-01-15');
    expect(addMonthsClamped('2028-02-29', 12)).toBe('2029-02-28');
  });

  it('TC-PR-06: extend into the named 90 + 60 period; days already moved count, the next ones are not known yet', () => {
    const terms = { probation_periods: [90, 60], renewal_clause_months: null };
    // Day 150 from 2026-03-01 is 2026-07-28; two days moved the first end.
    const moved = [
      { date: '2026-03-30', reason: 'EID_AL_FITR' as const },
      { date: '2026-04-02', reason: 'SICK_LEAVE' as const },
    ];
    expect(nextPeriodPreview(row({ moved_days: moved }), terms)).toEqual({ days: 60, earliest: '2026-07-30' });
    // TC-PR-05: no further period named → no extension.
    expect(nextPeriodPreview(row(), { probation_periods: null, renewal_clause_months: null })).toBeNull();
    expect(nextPeriodPreview(row({ stage: 1 }), terms)).toBeNull();
    expect(nextPeriodPreview(row(), null)).toBeNull();
  });

  it('defaults of a renewal and of the last working day, as the server takes them', () => {
    const contractRow = row({ subject: 'CONTRACT_END', due_date: '2026-12-31', offered: ['RENEW', 'NOT_RENEW'] });
    expect(defaultRenewalEnd(contractRow, CONTRACT, 12)).toBe('2027-12-31');
    // Same length: 2026-12-31 is 729 days after 2025-01-01; 729 days after 2027-01-01 (2028 is a leap year).
    expect(defaultRenewalEnd(contractRow, CONTRACT, null)).toBe('2028-12-30');
    expect(defaultRenewalEnd(contractRow, null, null)).toBeNull();
    expect(defaultLastDay(contractRow, 'NOT_RENEW', TODAY)).toBe('2026-12-31');
    expect(defaultLastDay(row({ due_date: '2026-12-20' }), 'NOT_RENEW', TODAY)).toBe(TODAY);
    expect(defaultLastDay(row(), 'END', TODAY)).toBe(TODAY);
    expect(defaultLastDay(row(), 'CONFIRM', TODAY)).toBeNull();
  });

  it('first period: the named one, else from the start to the probation end', () => {
    expect(firstPeriodOf({ start_date: '2026-03-01', probation_end_date: '2026-05-29' }, { probation_periods: null, renewal_clause_months: null })).toBe(90);
    expect(firstPeriodOf({ start_date: '2026-03-01', probation_end_date: '2026-07-30' }, { probation_periods: [90, 60], renewal_clause_months: null })).toBe(90);
    expect(firstPeriodOf({ start_date: '2026-03-01', probation_end_date: null }, { probation_periods: null, renewal_clause_months: null })).toBeNull();
  });
});

describe('list', () => {
  const rows = [row(), row({ contract_id: 'c2', late: true, offered: ['CONFIRM'] }), row({ contract_id: 'c3', subject: 'CONTRACT_END', offered: ['RENEW', 'NOT_RENEW'] })];

  it('filters and counts', () => {
    expect(filterCounts(rows)).toEqual({ ALL: 3, LATE: 1, PROBATION_END: 2, CONTRACT_END: 1 });
    expect(filterRows(rows, 'LATE').map((one) => one.contract_id)).toEqual(['c2']);
    expect(filterRows(rows, 'CONTRACT_END').map((one) => one.contract_id)).toEqual(['c3']);
  });

  it('never offers what opens an exit case without that right, and says so', () => {
    expect(decisionsFor(rows[0]!, { mayOpenExitCase: false })).toEqual(['CONFIRM', 'EXTEND']);
    expect(decisionsFor(rows[2]!, { mayOpenExitCase: false })).toEqual(['RENEW']);
    expect(decisionsFor(rows[2]!, { mayOpenExitCase: true })).toEqual(['RENEW', 'NOT_RENEW']);
    expect(endingHidden(rows[1]!, false)).toBe(false);
    expect(endingHidden(rows[2]!, false)).toBe(true);
  });
});

describe('decision form', () => {
  it('checks like the server', () => {
    const empty = emptyDecision(null);
    expect(validateDecision(empty, row(), { today: TODAY })).toEqual({ decision: 'review.error.chooseDecision', reason: 'review.error.reasonRequired' });
    const long = { ...empty, decision: 'CONFIRM' as const, reason: 'ع'.repeat(501) };
    expect(validateDecision(long, row(), { today: TODAY })).toEqual({ reason: 'review.error.reasonTooLong' });
    const endRow = row({ due_date: '2027-01-10' });
    const end = { ...empty, decision: 'END' as const, reason: 'x', last_working_day: '2026-12-20' };
    expect(validateDecision(end, endRow, { today: TODAY })).toEqual({ last_working_day: 'review.error.lastDayBeforeToday' });
    expect(validateDecision({ ...end, last_working_day: '2027-01-11' }, endRow, { today: TODAY })).toEqual({ last_working_day: 'review.error.lastDayAfterProbation' });
    expect(validateDecision({ ...end, last_working_day: '2027-01-10' }, endRow, { today: TODAY })).toEqual({});
  });

  it('u771-1: NOT_RENEW before the end refuses a later last day and flags an earlier one (Arts. 55, 77)', () => {
    const contractRow = row({ subject: 'CONTRACT_END', due_date: '2027-02-04', offered: ['RENEW', 'NOT_RENEW'] });
    const values = { ...emptyDecision(null, 'NOT_RENEW'), reason: 'x' };
    expect(lastDayCap(contractRow, 'NOT_RENEW', TODAY)).toBe('2027-02-04');
    expect(validateDecision({ ...values, last_working_day: '2027-02-05' }, contractRow, { today: TODAY })).toEqual({ last_working_day: 'review.error.lastDayAfterEnd' });
    expect(validateDecision({ ...values, last_working_day: '2027-02-04' }, contractRow, { today: TODAY })).toEqual({});
    expect(notRenewEarly(contractRow, '2027-01-15', TODAY)).toBe(true);
    expect(notRenewEarly(contractRow, '2027-02-04', TODAY)).toBe(false);
    expect(notRenewEarly(contractRow, '', TODAY)).toBe(false);
    // Once the end passed there is no cap: the last day is today or later (R-CT-04/06 warning instead).
    const late = row({ subject: 'CONTRACT_END', due_date: '2026-12-01', late: true, offered: ['RENEW', 'NOT_RENEW'] });
    expect(lastDayCap(late, 'NOT_RENEW', TODAY)).toBeNull();
    expect(validateDecision({ ...values, last_working_day: '2027-03-01' }, late, { today: TODAY })).toEqual({});
    expect(notRenewEarly(late, '2027-01-15', TODAY)).toBe(false);
  });

  it('R-CT-05: a non-Saudi renewal is fixed term only; an end before the next start is refused', () => {
    const contractRow = row({ subject: 'CONTRACT_END', saudi: false, due_date: '2026-12-31', offered: ['RENEW', 'NOT_RENEW'] });
    const values = emptyDecision(CONTRACT, 'RENEW');
    const open = { ...values, reason: 'x', renewal: { ...values.renewal, contract_type: 'INDEFINITE' } };
    expect(validateDecision(open, contractRow, { today: TODAY })).toEqual({ contract_type: 'review.error.nonSaudiFixed' });
    const early = { ...values, reason: 'x', renewal: { ...values.renewal, end_date: '2026-12-31' } };
    expect(validateDecision(early, contractRow, { today: TODAY })).toEqual({ end_date: 'review.error.renewalBeforeStart' });
  });

  it.each(TYPED_HUNDREDTHS)('a renewal salary typed as %s is read right or refused', (typed, halalas) => {
    const ending = row({ subject: 'CONTRACT_END' });
    const values = { ...emptyDecision(null, 'RENEW'), reason: 'Good work' };
    values.renewal = { ...values.renewal, basic_salary: typed };
    expect(validateDecision(values, ending, { today: TODAY }).basic_salary).toBe(halalas === null ? 'contractForm.error.money' : undefined);
    if (halalas !== null) expect(toDecisionInput(ending, values, null).renewal?.basic_salary).toBe(halalas);
  });

  it('sends only the terms that change; empty boxes keep the current contract (no probation field: R-PR-12)', () => {
    const contractRow = row({ subject: 'CONTRACT_END', due_date: '2026-12-31', offered: ['RENEW', 'NOT_RENEW'] });
    const values = emptyDecision(CONTRACT, 'RENEW');
    const same = toDecisionInput(contractRow, { ...values, reason: ' renewed ' }, CONTRACT);
    expect(same).toEqual({
      employee_id: 'e1',
      contract_id: 'c1',
      subject: 'CONTRACT_END',
      decision: 'RENEW',
      reason: 'renewed',
      last_working_day: null,
      renewal: { contract_type: 'FIXED', end_date: null },
    });
    const raised = toDecisionInput(contractRow, { ...values, reason: 'x', renewal: { ...values.renewal, basic_salary: '10,000', other_allowances: '' } }, CONTRACT);
    expect(raised.renewal).toEqual({ contract_type: 'FIXED', end_date: null, basic_salary: 1000000 });
    const ended = toDecisionInput(row(), { ...emptyDecision(null, 'END'), reason: 'x', last_working_day: '2027-01-02' }, null);
    expect(ended).toMatchObject({ decision: 'END', last_working_day: '2027-01-02', renewal: null });
    const confirmed = toDecisionInput(row(), { ...emptyDecision(null, 'CONFIRM'), reason: 'x', last_working_day: '2027-01-02' }, null);
    expect(confirmed.last_working_day).toBeNull();
  });

  it('puts every server refusal into a field or one sentence', () => {
    expect(decisionRefusal(failure('CONFLICT', [{ field: 'decision', code: 'ALREADY_DECIDED' }]))).toEqual({ errors: {}, message: 'review.error.ALREADY_DECIDED', reread: true });
    for (const field of ['housing_allowance', 'renewal.housing_allowance']) expect(decisionRefusal(failure('CONFLICT', [{ field, code: 'ITEM_OFF' }])).errors).toEqual({ housing_allowance: 'contractForm.error.housingOff' });
    expect(decisionRefusal(failure('CONFLICT', [{ field: 'subject', code: 'NOT_DUE' }])).message).toBe('review.error.NOT_DUE');
    expect(decisionRefusal(failure('CONFLICT', [{ field: 'employee_id', code: 'OWN_RECORD' }]))).toMatchObject({ message: 'review.error.OWN_RECORD', reread: false });
    expect(decisionRefusal(failure('CONFLICT', [{ field: 'employee_id', code: 'OPEN_CASE' }])).message).toBe('review.error.OPEN_CASE');
    expect(decisionRefusal(failure('VALIDATION_FAILED', [{ field: 'decision', code: 'NO_NEXT_PERIOD' }])).message).toBe('review.error.NO_NEXT_PERIOD');
    expect(decisionRefusal(failure('VALIDATION_FAILED', [{ field: 'decision', code: 'PROBATION_OVER' }])).message).toBe('review.error.PROBATION_OVER');
    expect(decisionRefusal(failure('NOT_FOUND', []))).toMatchObject({ message: 'review.error.NOT_FOUND', reread: true });
    expect(decisionRefusal(failure('VALIDATION_FAILED', [{ field: 'last_working_day', code: 'LAST_DAY_AFTER_END' }])).errors).toEqual({ last_working_day: 'review.error.lastDayAfterEnd' });
    expect(
      decisionRefusal(
        failure('VALIDATION_FAILED', [
          { field: 'renewal.contract_type', code: 'NON_SAUDI_FIXED_ONLY' },
          { field: 'renewal.end_date', code: 'BEFORE_START_DATE' },
          { field: 'renewal.weekly_hours', code: 'OUT_OF_RANGE' },
          { field: 'renewal.basic_salary', code: 'NEGATIVE' },
          { field: 'last_working_day', code: 'BEFORE_TODAY' },
          { field: 'reason', code: 'INVALID_VALUE' },
        ]),
      ),
    ).toEqual({
      errors: {
        contract_type: 'review.error.nonSaudiFixed',
        end_date: 'review.error.renewalBeforeStart',
        weekly_hours: 'contractForm.error.hours',
        basic_salary: 'contractForm.error.money',
        last_working_day: 'review.error.lastDayBeforeToday',
        reason: 'review.error.reasonRequired',
      },
      message: null,
      reread: false,
    });
    expect(decisionRefusal(failure('VALIDATION_FAILED', [{ field: 'last_working_day', code: 'BEFORE_NOTICE' }])).errors).toEqual({ last_working_day: 'review.error.lastDayRefused' });
    expect(decisionRefusal(failure('INTERNAL', []))).toEqual({ errors: {}, message: null, reread: false });
  });
});

describe('end terms', () => {
  it('R-PR-08: consecutive periods named at signing, at most three and 180 days together', () => {
    expect(validateEndTerms({ more: ['60', ''], renews: false, months: '' }, 90)).toEqual({});
    expect(validateEndTerms({ more: ['60', '40'], renews: false, months: '' }, 90)).toEqual({ periods: 'review.terms.error.TOO_LONG' });
    expect(validateEndTerms({ more: ['0'], renews: false, months: '' }, 90)).toEqual({ periods: 'review.terms.error.NOT_POSITIVE' });
    expect(validateEndTerms({ more: ['30'], renews: false, months: '' }, null)).toEqual({ periods: 'review.terms.error.NO_PROBATION' });
    expect(validateEndTerms({ more: [], renews: true, months: '121' }, null)).toEqual({ months: 'review.terms.error.months' });
    expect(toEndTerms({ more: ['60', ''], renews: true, months: '12' }, 90)).toEqual({ probation_periods: [90, 60], renewal_clause_months: 12 });
    expect(toEndTerms({ more: ['', ''], renews: false, months: '12' }, 90)).toEqual({ probation_periods: null, renewal_clause_months: null });
    expect(endTermsValues({ probation_periods: [90, 60], renewal_clause_months: 24 })).toEqual({ more: ['60'], renews: true, months: '24' });
  });

  it('maps the end-terms refusals', () => {
    expect(endTermsRefusal(failure('CONFLICT', [{ field: 'probation_periods', code: 'DECIDED' }]))).toEqual({ errors: {}, message: 'review.terms.error.DECIDED' });
    expect(endTermsRefusal(failure('VALIDATION_FAILED', [{ field: 'probation_periods', code: 'FIRST_PERIOD_MISMATCH' }, { field: 'renewal_clause_months', code: 'OUT_OF_RANGE' }]))).toEqual({
      errors: { periods: 'review.terms.error.FIRST_PERIOD_MISMATCH', months: 'review.terms.error.months' },
      message: null,
    });
  });
});
