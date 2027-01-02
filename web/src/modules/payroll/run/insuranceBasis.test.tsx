import { screen, within } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { renderScreen } from '@/test/fakeApi';
import type { Payslip } from '../payrollTypes';
import { Insurance } from './PersonDrawer';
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

  it('shows both shares by branch when his rate has them, and nothing of it otherwise', () => {
    const shares = { insurable_wage: 1_000_000, employee_share: 97_500, employer_share: 117_500, total: 215_000 };
    const branches = [
      { branch: 'ANNUITIES' as const, employee_share: 90_000, employer_share: 90_000 },
      { branch: 'HAZARDS' as const, employee_share: 0, employer_share: 20_000 },
    ];
    const client = createMockApiClient([]);
    const open = (social_insurance: Payslip['social_insurance']) =>
      renderScreen(<Insurance payslip={{ ...slip({}, { social_insurance }), employee_id: 'e1' } as Payslip} establishment={undefined} />, { client, permissions: grantedPermissions([]) });
    const first = open({ ...shares, branches });
    expect(within(screen.getByRole('table', { name: 'الحصص بحسب الفرع' })).getByRole('row', { name: /الأخطار المهنية/ })).toHaveTextContent(/200/);
    first.unmount();
    open(shares);
    expect(screen.queryByRole('table')).toBeNull();
  });

  it('explains the insured wage by the fixed commission in it, and says nothing when none counted', () => {
    const client = createMockApiClient([]);
    const open = (facts: Partial<Payslip['facts']>) =>
      renderScreen(<Insurance payslip={{ ...slip(facts, { social_insurance: nothing }), employee_id: 'e1' } as Payslip} establishment={undefined} />, { client, permissions: grantedPermissions([]) });
    const first = open({ insurable_commission: 150_000 });
    expect(screen.getByText(/عمولة شهرية ثابتة، قدرها عن شهر كامل/)).toHaveTextContent('1,500.00');
    first.unmount();
    open({});
    expect(screen.queryByText(/عمولة/)).toBeNull();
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
