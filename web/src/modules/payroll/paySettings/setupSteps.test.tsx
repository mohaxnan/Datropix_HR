import { screen, waitFor, within } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { seedLoanTypes } from '@/mocks/loanTypeHandlers';
import { createLoansDb, createLoansHandlers } from '@/mocks/loansHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { createSettingsHandlers } from '@/mocks/settingsHandlers';
// Loaded with the file: the page loads it late, and the wait of the first test would pay for that.
import '@/modules/payroll/paySettings/PaySections';
import { SettingsRoutePage } from '@/modules/settings/SettingsRoutePage';
import { renderScreen } from '@/test/fakeApi';

// The pay components step by step (T-0280): the same tabs one after the other, with nothing to delete.
vi.setConfig({ testTimeout: 20_000 });

const PAGE = '/admin/settings/pay-components';
const READ = [PERMISSION.payrollRunRead, PERMISSION.settingsRead];
const MANAGE = [...READ, PERMISSION.payrollRunManage, PERMISSION.payrollComponentManage, PERMISSION.loansManage, PERMISSION.settingsUpdate];

function open(address: string, codes: string[] = MANAGE, locale?: 'en') {
  const people = createPeopleDb({ count: 4 });
  const loans = createLoansDb();
  seedLoanTypes(loans, loans.loans[0]!);
  const client = createMockApiClient([...createSettingsHandlers({ loans }), ...createLoansHandlers(loans), ...createPeopleHandlers(people), ...createPayrollHandlers(createPayrollDb({ people }))]);
  window.history.replaceState(null, '', address);
  return renderScreen(<SettingsRoutePage />, { client, permissions: grantedPermissions(codes), ...(locale ? { locale } : {}) });
}
const address = () => `${window.location.pathname}${window.location.search}`;
const steps = () => within(screen.getByRole('list', { name: 'خطوات الإعداد' })).getAllByRole('listitem');
const current = () => steps().find((one) => one.getAttribute('aria-current') === 'step')!;

afterEach(() => window.history.replaceState(null, '', '/'));

describe('the set-up of the pay components', () => {
  it('goes through the four steps and ends on the page of the pay components', async () => {
    const { user } = open(PAGE);
    await user.click(await screen.findByRole('link', { name: 'إعداد خطوة بخطوة' }));
    expect(steps()).toHaveLength(4);
    expect(current()).toHaveTextContent('البدلات');
    expect(screen.queryByRole('link', { name: 'مصاريف أخرى' })).toBeNull();
    for (const [name, heading] of [['السلف', 'إضافة سلفة'], ['الأجور المتغيرة', 'أضف المكافآت المتغيرة ودفعات المرة الواحدة'], ['الخصومات', 'الخصومات']] as const) {
      await user.click(screen.getByRole('link', { name: 'التالي' }));
      await waitFor(() => expect(current()).toHaveTextContent(name));
      await waitFor(() => expect(screen.getAllByRole('heading', { level: 2, name: heading })[0]).toHaveFocus());
    }
    expect(screen.queryByRole('link', { name: 'التالي' })).toBeNull();
    await user.click(screen.getByRole('link', { name: 'عودة' }));
    await waitFor(() => expect(current()).toHaveTextContent('الأجور المتغيرة'));
    await user.click(screen.getByRole('link', { name: 'التالي' }));
    await user.click(await screen.findByRole('link', { name: 'تأكيد' }));
    expect(address()).toBe(PAGE);
    expect(screen.getByRole('link', { name: 'مصاريف أخرى' })).toBeInTheDocument();
  });

  it.each(['allowances', 'loans', 'additions', 'deductions'])('the step %s has the pencil and the switch of each row, and the bin only on the tab', async (tab) => {
    const first = open(`${PAGE}?tab=${tab}`);
    expect((await screen.findAllByRole('button', { name: /^حذف: / })).length).toBeGreaterThan(0);
    first.unmount();
    open(`${PAGE}?tab=${tab}&setup=1`);
    // The rows a bin would stand on are there.
    expect((await screen.findAllByRole('link', { name: /^تعديل: / })).length).toBeGreaterThan(0);
    await waitFor(() => expect(screen.queryByText(/^جارٍ/)).toBeNull());
    expect((await screen.findAllByRole('switch')).length).toBeGreaterThan(0);
    expect(screen.queryByRole('button', { name: /^حذف: / })).toBeNull();
  });

  it('a form opened in a step leads back to it', async () => {
    const { user } = open(`${PAGE}?tab=deductions&setup=1`);
    await user.click((await screen.findAllByRole('link', { name: /^تعديل: / })).at(-1)!);
    expect(address()).toContain('item=');
    expect(address()).toContain('setup=1');
    await user.click(await screen.findByRole('link', { name: 'العودة إلى الخصومات' }));
    await waitFor(() => expect(current()).toHaveTextContent('الخصومات'));
  });

  it('is offered to who may change the pay components; without the loans there is no step for them', async () => {
    const first = open(PAGE, READ);
    await screen.findByRole('navigation', { name: 'أقسام الصفحة' }).catch(() => undefined);
    expect(screen.queryByRole('link', { name: 'إعداد خطوة بخطوة' })).toBeNull();
    first.unmount();
    open(`${PAGE}?tab=allowances&setup=1`, [PERMISSION.payrollRunRead, PERMISSION.payrollComponentManage]);
    await waitFor(() => expect(steps()).toHaveLength(3));
    expect(screen.getByRole('link', { name: 'التالي' })).toHaveAttribute('href', `${PAGE}?tab=additions&setup=1`);
  });

  it('reads in English', async () => {
    open(`${PAGE}?tab=deductions&setup=1`, MANAGE, 'en');
    expect(await screen.findByRole('link', { name: 'Confirm' })).toHaveAttribute('href', PAGE);
    expect(screen.getByRole('list', { name: 'Steps of the set-up' })).toBeInTheDocument();
  });
});
