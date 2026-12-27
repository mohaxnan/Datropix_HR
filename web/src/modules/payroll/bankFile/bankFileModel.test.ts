import { describe, expect, it } from 'vitest';
import {
  type MudadFinding,
  bankFileServerErrors,
  findingFix,
  findingsByLevel,
  headerGapFix,
  orderedGaps,
  peopleAt,
  skipFix,
  valueDateProblem,
} from './bankFileModel';

const RUN = '11111111-1111-4111-8111-111111111111';
const E1 = '22222222-2222-4222-8222-222222222222';
const E2 = '33333333-3333-4333-8333-333333333333';

const finding = (over: Partial<MudadFinding>): MudadFinding => ({
  employee_id: E1,
  employee_code: 'E001',
  code: 'NOT_SPLIT',
  level: 'ERROR',
  value: null,
  limit: null,
  skip_reason: null,
  ...over,
});

describe('bank file (WPS) rules (T-0244 S9a)', () => {
  it('the payment date is today or later, as the server says (400 IN_THE_PAST)', () => {
    expect(valueDateProblem('2026-12-27', '2026-12-27')).toBeNull();
    expect(valueDateProblem('2026-12-31', '2026-12-27')).toBeNull();
    expect(valueDateProblem('2026-12-26', '2026-12-27')).toBe('bankFile.error.IN_THE_PAST');
    expect(valueDateProblem('', '2026-12-27')).toBe('bankFile.error.valueDateRequired');
    expect(valueDateProblem('2026-13-01', '2026-12-27')).toBe('bankFile.error.valueDateFormat');
    expect(bankFileServerErrors([{ field: 'value_date', code: 'IN_THE_PAST' }])).toEqual({ value_date: 'bankFile.error.IN_THE_PAST' });
    expect(bankFileServerErrors([{ field: 'status', code: 'RUN_NOT_LOCKED' }])).toEqual({});
  });

  it('header gaps stand in file order; the establishment account has no screen yet', () => {
    expect(orderedGaps(['MHRSD_ESTABLISHMENT_NUMBER', 'PAYROLL_BANK'])).toEqual(['PAYROLL_BANK', 'MHRSD_ESTABLISHMENT_NUMBER']);
    expect(orderedGaps(undefined)).toEqual([]);
    expect(headerGapFix('BANK_ESTABLISHMENT_ID')).toBe('/admin/company?tab=entities');
    expect(headerGapFix('ESTABLISHMENT_ACCOUNT')).toBe('/admin/company?tab=entities');
  });

  it('each reason to leave someone out leads where it is put right, or nowhere when nothing is wrong', () => {
    expect(skipFix('NO_IBAN', E1, RUN)).toBe(`/people/employees/${E1}/edit?field=iban`);
    expect(skipFix('NO_ID_NUMBER', E1, RUN)).toBe(`/people/employees/${E1}/edit?field=id_number`);
    expect(skipFix('CASH', E1, RUN)).toBe(`/people/employees/${E1}?tab=pay`);
    expect(skipFix('MISSING_ACCOUNT', E1, RUN)).toBe(`/people/employees/${E1}?tab=pay`);
    expect(skipFix('SPLIT_MISMATCH', E1, RUN)).toBe(`/payroll/runs/${RUN}/payslips/${E1}`);
    expect(skipFix('SPLIT_MISMATCH', E1, null)).toBeNull();
    expect(skipFix('ALREADY_PAID', E1, RUN)).toBeNull();
    expect(skipFix('WITH_LATER_SALARY', E1, RUN)).toBeNull();
  });
});

describe('Mudad pre-check grouping', () => {
  it('groups by level, hardest first, keeping the server order inside a level', () => {
    const findings = [
      finding({ code: 'GOSI_WAGE_UNKNOWN', level: 'UNCHECKED' }),
      finding({ code: 'DEDUCTIONS_OVER_HALF', level: 'ALERT', employee_id: E2 }),
      finding({ code: 'NOT_SPLIT', level: 'ERROR' }),
      finding({ code: 'PAID_TWICE', level: 'ALERT' }),
    ];
    const groups = findingsByLevel(findings);
    expect(groups.map((group) => group.level)).toEqual(['ERROR', 'ALERT', 'UNCHECKED']);
    expect(groups[1]!.findings.map((one) => one.code)).toEqual(['DEDUCTIONS_OVER_HALF', 'PAID_TWICE']);
    expect(peopleAt(groups[1]!.findings)).toBe(2);
    expect(peopleAt([finding({}), finding({ code: 'DEDUCTIONS_OVER_HALF' })])).toBe(1);
  });

  it('every code leads to the place to fix it', () => {
    expect(findingFix(finding({ code: 'NOT_SPLIT' }), RUN)).toEqual({ href: `/payroll/runs/${RUN}/payslips/${E1}`, label: 'mudad.fix.payslip' });
    expect(findingFix(finding({ code: 'BASIC_ABOVE_GOSI_WAGE' }), RUN)!.href).toBe(`/people/employees/${E1}?tab=pay`);
    expect(findingFix(finding({ code: 'GOSI_WAGE_UNKNOWN' }), RUN)!.label).toBe('mudad.fix.gosiWage');
    expect(findingFix(finding({ code: 'CASH_NOT_EXEMPT' }), RUN)!.href).toBe('/admin/settings/payroll?focus=payroll.cash_exemption_reference');
    expect(findingFix(finding({ code: 'OVER_30_DAYS_SINCE_LAST_WAGE' }), RUN)!.href).toBe('/payroll/open-payments');
    expect(findingFix(finding({ code: 'PAID_TWICE' }), RUN)).toEqual({ href: `/payroll/runs/${RUN}/payslips/${E1}`, label: 'mudad.fix.payslip' });
    expect(findingFix(finding({ code: 'NOT_IN_FILE', skip_reason: 'NO_IBAN' }), RUN)).toEqual({
      href: `/people/employees/${E1}/edit?field=iban`,
      label: 'mudad.fix.skip.NO_IBAN',
    });
    expect(findingFix(finding({ code: 'NOT_IN_FILE', skip_reason: 'WITH_LATER_SALARY' }), RUN)).toBeNull();
  });
});
