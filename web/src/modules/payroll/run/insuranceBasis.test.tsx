import { screen } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { renderScreen } from '@/test/fakeApi';
import type { Payslip } from '../payrollTypes';
import { InsuranceBasis, insuranceWords } from './InsuranceBasis';

type Shown = Parameters<typeof insuranceWords>[0];
const slip = (facts: Partial<Payslip['facts']>, over: Partial<Shown> = {}): Shown => ({ facts: facts as Payslip['facts'], gosi_regime: 'SAUDI_LEGACY', ...over });
const nothing = { insurable_wage: 500000, employee_share: 0, employer_share: 10000, total: 10000 };

describe('what his insurance rests on, in the run page (T-0291)', () => {
  it.each([
    ['older payslip: nothing is said', slip({}), []],
    ['older payslip of a non-Saudi: nothing is said', slip({}, { gosi_regime: 'NON_SAUDI', social_insurance: nothing }), []],
    ['not Saudi, without an insurable wage', slip({ gosi_basis: 'RECORDED' }, { gosi_regime: 'NON_SAUDI', social_insurance: { ...nothing, insurable_wage: 0 } }), ['RECORDED']],
    ['recorded', slip({ gosi_basis: 'RECORDED' }), ['RECORDED']],
    ['assumed, Saudi', slip({ gosi_basis: 'ASSUMED' }), ['ASSUMED']],
    ['assumed, not Saudi', slip({ gosi_basis: 'ASSUMED' }, { gosi_regime: 'NON_SAUDI', social_insurance: nothing }), ['noShare', 'ASSUMED_OTHER']],
    ['not registered', slip({ gosi_basis: 'RECORDED', gosi_reduction: 'NOT_REGISTERED' }, { gosi_regime: 'NON_SAUDI' }), ['NOT_REGISTERED', 'RECORDED']],
    ['hazards only', slip({ gosi_basis: 'RECORDED', gosi_reduction: 'HAZARDS_ONLY' }, { social_insurance: nothing }), ['HAZARDS_ONLY', 'RECORDED']],
  ])('%s', (_, payslip, words) => {
    expect(insuranceWords(payslip)).toEqual(words);
  });

  it('links to the facts in his file for who may open it, and only for him', () => {
    const payslip = { ...slip({ gosi_basis: 'RECORDED', gosi_reduction: 'NOT_REGISTERED' }), employee_id: 'e1' } as Payslip;
    const client = createMockApiClient([]);
    const first = renderScreen(<InsuranceBasis payslip={payslip} />, { client, permissions: grantedPermissions([PERMISSION.employeeRead]) });
    expect(screen.getByText(/ملفه يقول إنه غير مسجل في التأمينات/)).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'بيانات التأمينات في ملفه' })).toHaveAttribute('href', expect.stringContaining('e1'));
    first.unmount();
    renderScreen(<InsuranceBasis payslip={payslip} />, { client, permissions: grantedPermissions([]) });
    expect(screen.queryByRole('link')).toBeNull();
  });
});
