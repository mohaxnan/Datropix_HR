import { describe, expect, it } from 'vitest';
import {
  EMPTY_CALCULATOR,
  calculateSettlement,
  daysInclusive,
  formatYears,
  fractionFor,
  fractionKey,
  mulDiv,
  rateBp,
  serviceLength,
  validateCalculator,
  yearsX1000,
} from './eosModel';

const WAGE = { basic: 700_000, housing: 250_000, other: 50_000 }; // base 9,500 SAR; leave wage 10,000 SAR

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

  it('builds the lines: two periods, the resignation reduction, leave, loans', () => {
    const result = calculateSettlement({ ...base, termination_type: 'RESIGNATION' });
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
