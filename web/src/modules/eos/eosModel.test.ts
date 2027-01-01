import { describe, expect, it } from 'vitest';
import {
  EMPTY_CALCULATOR,
  calculateSettlement,
  custodyFormOf,
  custodyServerErrors,
  daysInclusive,
  isConfirmationOutdated,
  isCustodyOutstanding,
  uncharged,
  validateCustody,
  formatYears,
  fractionFor,
  fractionKey,
  mulDiv,
  rateBp,
  serviceLength,
  validateCalculator,
  yearsX1000,
} from './eosModel';

const WAGE = { basic: 700_000, housing: 250_000, other: 50_000 }; // 10,000 SAR a month; 9,500 under a rule that leaves `other` out of the award

describe('service length', () => {
  it('counts both the first and the last day', () => {
    expect(daysInclusive('2024-01-01', '2024-01-01')).toBe(1);
    expect(daysInclusive('2020-01-01', '2026-12-31')).toBe(2557);
    expect(daysInclusive('2024-06-10', '2024-06-09')).toBe(0);
  });

  it('splits into calendar years, months and days', () => {
    expect(serviceLength('2020-01-01', '2026-12-31')).toEqual({ years: 7, months: 0, days: 0 });
    expect(serviceLength('2021-03-15', '2023-05-20')).toEqual({ years: 2, months: 2, days: 6 });
    expect(serviceLength('2021-01-31', '2021-03-01')).toEqual({ years: 0, months: 1, days: 2 });
  });
});

describe('arithmetic (mirrors the backend)', () => {
  it('rounds half away from zero', () => {
    expect(mulDiv(5, 1, 2)).toBe(3);
    expect(mulDiv(-5, 1, 2)).toBe(-3);
    expect(mulDiv(4, 1, 3)).toBe(1);
    expect(mulDiv(1, 1, 0)).toBe(0);
  });

  it('applies Art. 85 to a resignation, none under Art. 80, all otherwise', () => {
    expect(fractionFor('RESIGNATION', 729)).toEqual([0, 1]);
    expect(fractionFor('RESIGNATION', 730)).toEqual([1, 3]);
    expect(fractionFor('RESIGNATION', 1825)).toEqual([2, 3]);
    expect(fractionFor('RESIGNATION', 3650)).toEqual([1, 1]);
    expect(fractionFor('ART_80_DISMISSAL', 5000)).toEqual([0, 1]);
    expect(fractionFor('FORCE_MAJEURE', 10)).toEqual([1, 1]);
  });
});

describe('calculateSettlement', () => {
  const base = { hire_date: '2020-01-01', last_working_day: '2026-12-31', wage: WAGE, leave_days_x100: 1050, loan_outstanding: 500_000 };

  it('the built-in rule counts the other allowances of the contract for the award too (q1012-4)', () => {
    const result = calculateSettlement({ ...base, termination_type: 'CONTRACT_END' });
    expect(result.wage_base).toBe(1_000_000);
    expect(result.full_award).toBe(2_500_000 + 2_005_479);
    expect(result.leave_encashment).toBe(350_000);
  });

  it('builds the lines: two periods, the resignation reduction, leave, loans; here the rule leaves `other` out', () => {
    const result = calculateSettlement({ ...base, termination_type: 'RESIGNATION', other_in_award: false });
    expect(result.service_days).toBe(2557);
    expect(result.wage_base).toBe(950_000);
    expect(result.full_award).toBe(2_375_000 + 1_905_205);
    expect(result.award_fraction).toBe('2/3');
    expect(result.award_amount).toBe(2_853_470);
    expect(result.leave_encashment).toBe(350_000);
    expect(result.net_amount).toBe(2_853_470 + 350_000 - 500_000);
    expect(result.lines.map((line) => [line.code, line.amount])).toEqual([
      ['EOS_FIRST_PERIOD', 2_375_000],
      ['EOS_LATER_PERIOD', 1_905_205],
      ['RESIGNATION_REDUCTION', 4_280_205 - 2_853_470],
      ['LEAVE_ENCASHMENT', 350_000],
      ['LOAN_OUTSTANDING', 500_000],
    ]);
    expect(result.warnings).toEqual([]);
  });

  it('goes negative (and warns) when loans exceed the dues', () => {
    const result = calculateSettlement({ ...base, termination_type: 'ART_80_DISMISSAL', leave_days_x100: 0, loans_in_payroll: 100 });
    expect(result.lines.find((line) => line.code === 'NO_AWARD')).toBeDefined();
    expect(result.award_amount).toBe(0);
    expect(result.net_amount).toBe(-500_000);
    expect(result.warnings).toEqual(['LOANS_IN_PAYROLL', 'NET_NEGATIVE']);
  });
});

describe('display helpers and the form', () => {
  it('formats years, fractions and rates', () => {
    expect(formatYears(yearsX1000(1825))).toBe('5.000');
    expect(formatYears(yearsX1000(732))).toBe('2.005');
    expect(formatYears(yearsX1000(73))).toBe('0.200');
    expect(['0/1', '1/3', '2/3', '1/1', '3/4', 'x'].map(fractionKey)).toEqual(['NONE', 'THIRD', 'TWO_THIRDS', 'FULL', 'OTHER', 'OTHER']);
    expect(rateBp('5000bp')).toBe(5000);
    expect(rateBp('1/3')).toBeNull();
  });

  it('checks the calculator fields', () => {
    expect(validateCalculator(EMPTY_CALCULATOR)).toEqual({
      employee_id: 'form.required',
      termination_type: 'form.required',
      last_working_day: 'form.required',
    });
    expect(
      validateCalculator({ employee_id: 'e', termination_type: 'RESIGNATION', last_working_day: '2019-01-01', note: '' }, '2020-01-01'),
    ).toEqual({ last_working_day: 'calc.error.beforeHire' });
  });
});

describe('custody resolution form (T-0125)', () => {
  const item = (id: string, charge: number | null = null) => ({
    assignment_id: id,
    asset_id: `asset-${id}`,
    asset_code: `IT-${id}`,
    category: 'LAPTOP' as const,
    assigned_on: '2026-01-01',
    book_value: 100_000,
    charge,
  });
  const items = [item('a'), item('b')];

  it('starts from the saved charges (riyals) and reason', () => {
    expect(custodyFormOf({ custody: [item('a', 30_050), item('b')], custody_override_reason: 'saved reason text' })).toEqual({
      amounts: { a: '300.50', b: '' },
      reason: 'saved reason text',
    });
  });

  it('needs a 10–1000 character reason only while an item is left uncharged', () => {
    expect(uncharged(items, { amounts: { a: '10' }, reason: '' }).map((i) => i.assignment_id)).toEqual(['b']);
    expect(validateCustody(items, { amounts: { a: '10' }, reason: '' }).errors.reason).toBe('custody.error.reasonRequired');
    expect(validateCustody(items, { amounts: { a: '10' }, reason: '  short  ' }).errors.reason).toBe('custody.error.reasonShort');
    expect(validateCustody(items, { amounts: { a: '10' }, reason: 'x'.repeat(1001) }).errors.reason).toBe('custody.error.reasonLong');
    expect(validateCustody(items, { amounts: { a: '10' }, reason: ' a long enough reason ' }).body).toEqual({
      charges: [{ assignment_id: 'a', amount: 1_000 }],
      override_reason: 'a long enough reason',
    });
    // Everything charged: no reason sent.
    expect(validateCustody(items, { amounts: { a: '10', b: '2.5' }, reason: 'left over text' }).body).toEqual({
      charges: [
        { assignment_id: 'a', amount: 1_000 },
        { assignment_id: 'b', amount: 250 },
      ],
      override_reason: null,
    });
  });

  it('refuses a bad amount per item', () => {
    const { errors, body } = validateCustody(items, { amounts: { a: '0', b: '1.234' }, reason: '' });
    expect(body).toBeNull();
    expect(errors.amounts).toEqual({ a: 'custody.error.amount', b: 'custody.error.amount' });
  });

  it('maps the server field errors back to the items that were sent', () => {
    const sent = { charges: [{ assignment_id: 'b', amount: 100 }], override_reason: 'reason text here' };
    expect(custodyServerErrors([{ field: 'charges[0].assignment_id', code: 'NOT_OUTSTANDING' }], sent)).toEqual({
      amounts: { b: 'custody.error.notOutstanding' },
    });
    expect(custodyServerErrors([{ field: 'override_reason', code: 'TOO_LONG' }], sent)).toEqual({ amounts: {}, reason: 'custody.error.reasonLong' });
    expect(custodyServerErrors([{ field: 'status', code: 'NOT_DRAFT' }], sent)).toBeNull();
  });

  it('recognises the submit refusal for unresolved custody', () => {
    expect(isCustodyOutstanding({ code: 'CONFLICT', details: [{ field: 'custody', code: 'CUSTODY_OUTSTANDING' }] })).toBe(true);
    expect(isCustodyOutstanding({ code: 'CONFLICT', details: [{ field: 'status', code: 'NOT_DRAFT' }] })).toBe(false);
  });

  it('recognises the submit refusal for amounts that changed after they were confirmed (q917-5)', () => {
    expect(isConfirmationOutdated({ details: [{ field: 'exit_lines', code: 'CONFIRMATION_OUTDATED' }] })).toBe(true);
    expect(isConfirmationOutdated({ details: [{ field: 'exit_lines', code: 'NOTICE_AND_COMPENSATION_BOTH' }] })).toBe(false);
    expect(isConfirmationOutdated({ details: [] })).toBe(false);
  });
});
