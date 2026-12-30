import { configure, screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { sumOf } from '@/mocks/loansRules';
import { calculate, sendRun } from '@/mocks/payrollHandlers';
import { formatSar } from '../../payrollModel';
import { DEFAULT_VIEW, saveView } from '../../tableView';
import { closePanel, customise, exportChoices, exportTable, filterBy, openSummary, toggleColumns } from '../runPageTestKit';
import { type Api, NOW, type User, card, choose, drawer, label, openLoans, openSchedule, read, setup } from './loanTestKit';

// The loans of a person (T-0279 S2) together with the tools of the page (T-0278 S4): what one of them does while the other
// is open, chosen or out of date.
vi.setConfig({ testTimeout: 60_000 });
configure({ asyncUtilTimeout: 10_000 });

vi.mock('@/modules/auth/session', async (original) => ({
  ...(await original<typeof import('@/modules/auth/session')>()),
  useOptionalSession: () => ({ state: { status: 'signed-in', session: { membership_id: 'member-1', memberships: [] } } }),
}));

const LOAN = 'DEDUCTION:LOAN_INSTALLMENT';
const OLD_FIGURES = /^هذه الأرقام من قبل آخر تغيير/;
let files: string[];

beforeEach(() => {
  window.history.replaceState(null, '', '/payroll/runs/x');
  window.localStorage.clear();
  files = [];
  Object.assign(URL, { createObjectURL: vi.fn(() => 'blob:x'), revokeObjectURL: vi.fn() });
  vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(function (this: HTMLAnchorElement) {
    if (this.download) files.push(this.download);
  });
  vi.spyOn(window, 'matchMedia').mockImplementation((query) => ({ matches: true, media: query, addEventListener: () => {}, removeEventListener: () => {} }) as unknown as MediaQueryList);
});
afterEach(() => vi.restoreAllMocks());

const slipOf = (api: Api, id = api.person.id) => api.payroll.payslips.get(api.run.id)!.find((slip) => slip.employee_id === id)!;
const shownPeople = () => [...document.querySelectorAll('tr[data-employee]')].map((row) => row.getAttribute('data-employee'));
const heads = () => within(screen.getByRole('table', { name: /رواتب الموظفين/ })).getAllByRole('columnheader').map((head) => head.textContent);
const recalculate = async (user: User) => user.click(screen.getByRole('button', { name: 'أعد الحساب' }));

/** Skips this month from his card, saves, and goes back to the table. */
async function skipAndSave(api: Api, user: User) {
  await user.click(card(api).getByRole('button', { name: 'تخطّي قسط هذا الشهر' }));
  const panel = await drawer('تعديل السلفة');
  await user.click(panel.getByRole('button', { name: 'حفظ التغيير' }));
  await waitFor(() => expect(api.long.skipped_months).toHaveLength(1));
  await waitFor(() => expect(panel.queryByRole('button', { name: /^حفظ/ })).toBeNull());
  while (screen.queryByRole('dialog')) await user.keyboard('{Escape}');
}
/** His loans from the menu of his row, which needs no loan column. */
async function loansFromRow(api: Api, user: User) {
  await user.click((await api.row()).getByRole('button', { name: 'إجراءات أخرى' }));
  await user.click(await screen.findByRole('menuitem', { name: 'تفاصيل' }));
  const details = await drawer(api.person.full_name_ar);
  await user.click(details.getByText('المزيد عن راتبه هذا الشهر'));
  await user.click(details.getByRole('button', { name: 'السلف' }));
  const panel = await drawer('خصومات القروض');
  await panel.findAllByRole('region');
  return panel;
}

describe('loan changes that are not saved', () => {
  it('stay when a new calculation takes the person out of the filter, and can still be saved', async () => {
    let fail = true;
    const api = await setup({
      prepare: ({ payroll, loans }) => {
        const him = loans.people.employees[2]!.id;
        payroll.payslips.get(payroll.runs.find((one) => one.month === NOW)!.id)!.forEach((slip) => (slip.warnings = slip.employee_id === him ? ['NO_IBAN'] : []));
      },
      extra: ({ payroll }) => [
        http.post('*/v1/loans/:id/skipped-months', () => {
          if (!fail) return undefined;
          // Somebody else calculated the run meanwhile: nobody has a warning any more.
          const run = payroll.runs.find((one) => one.month === NOW)!;
          calculate(payroll, run);
          run.calculated_at = new Date(Date.parse(run.calculated_at!) + 60_000).toISOString();
          payroll.payslips.get(run.id)!.forEach((slip) => (slip.warnings = []));
          return HttpResponse.json({ error: { code: 'INTERNAL', message: 'x', request_id: 'r-1', details: [] } }, { status: 500 });
        }),
      ],
    });
    const { user } = api.show();
    await api.row();
    await filterBy(user, 'مَن لديهم تنبيهات فقط');
    expect(shownPeople()).toEqual([api.person.id]);
    const panel = await openSchedule(api, user);
    await choose(user, NOW, 'تخطّي');
    await user.click(panel.getByRole('button', { name: 'حفظ التغيير' }));
    expect(await panel.findByRole('alert')).toHaveTextContent('ما لم يُحفظ باقٍ');
    await waitFor(() => expect(shownPeople()).toEqual([]));
    // The drawer is still his, with what he chose.
    expect(panel.getByText(api.person.full_name_ar)).toBeInTheDocument();
    expect(read(NOW)[0]).toBe('0.00');
    // Leaving asks first, although his row is gone.
    await user.keyboard('{Escape}');
    await user.click((await drawer('إغلاق دون حفظ؟')).getByRole('button', { name: 'متابعة التعديل' }));
    fail = false;
    await user.click(panel.getByRole('button', { name: 'حفظ التغيير' }));
    await waitFor(() => expect(api.long.skipped_months).toHaveLength(1));
    expect(sumOf(api.long.installments.filter(({ status }) => status !== 'CANCELLED'))).toBe(api.long.principal);
  });
});

describe('the loans after a tool was used', () => {
  it('the steps go through the people of the filter with a loan, in the order of the table and over its pages', async () => {
    const api = await setup({ count: 60 });
    saveView('member-1', { ...DEFAULT_VIEW, design: 'old', sort: { by: 'net', down: true } });
    const { user } = api.show();
    await api.row(api.payroll.payslips.get(api.run.id)!.toSorted((a, b) => b.net_amount - a.net_amount)[0]!.employee_id);
    await user.click(screen.getByRole('button', { name: /^عدد الموظفين في الصفحة/ }));
    await user.click(await screen.findByRole('menuitemradio', { name: '10' }));
    await filterBy(user, 'تحويل بنكي');
    const payees = api.payroll.payslips.get(api.run.id)!.filter((slip) => api.people.employees.find((one) => one.id === slip.employee_id)!.iban).toSorted((a, b) => b.net_amount - a.net_amount || a.employee_code.localeCompare(b.employee_code));
    const withLoan = payees.filter((slip) => slip.facts.sources?.some((source) => source.record_kind === 'LOAN')).map((slip) => slip.employee_id);
    expect(withLoan.length).toBeGreaterThan(1);
    const pages = withLoan.map((id) => Math.floor(payees.findIndex((slip) => slip.employee_id === id) / 10) + 1);
    // They stand on different pages.
    expect(new Set(pages).size).toBeGreaterThan(1);
    if (pages[0]! > 1) await user.click(screen.getByRole('button', { name: `الصفحة ${pages[0]}` }));
    await openLoans(api, user, withLoan[0]);
    const name = (id: string) => api.people.employees.find((one) => one.id === id)!.full_name_ar;
    for (const [index, id] of withLoan.entries()) {
      const panel = await drawer('خصومات القروض');
      expect(await panel.findByText(name(id))).toBeInTheDocument();
      const next = panel.getByRole('button', { name: 'الموظف التالي' });
      expect(next).toHaveAttribute('aria-disabled', String(index === withLoan.length - 1));
      await user.click(next);
    }
  });

  it('a hidden loan column hides nothing that matters: the change is made, the run says it is out of date, the column comes back', async () => {
    const api = await setup();
    const { user } = api.show();
    await api.row();
    const standard = heads();
    await toggleColumns(user, 'قسط سلفة');
    expect(heads()).toEqual(standard.filter((head) => head !== 'قسط سلفة'));
    expect(screen.getByText(/^أخفيت بندًا واحدًا من الجدول/)).toBeInTheDocument();
    const before = slipOf(api).net_amount;

    await loansFromRow(api, user);
    await skipAndSave(api, user);
    // The net on screen is of the last calculation: the way to a new one stands there, with or without the column.
    expect(await screen.findByRole('button', { name: 'أعد الحساب' })).toBeInTheDocument();
    expect(document.querySelector(`tr[data-employee="${api.person.id}"]`)).toHaveTextContent(formatSar(before));
    await toggleColumns(user, 'قسط سلفة');
    expect(heads()).toEqual(standard);
    expect((await api.row()).getByRole('button', { name: /\(قسط سلفة/ })).toHaveTextContent('500.00');

    await toggleColumns(user, 'قسط سلفة');
    await recalculate(user);
    await waitFor(() => expect(document.querySelector(`tr[data-employee="${api.person.id}"]`)).toHaveTextContent(formatSar(before + 50_000)));
    expect(screen.queryByRole('button', { name: 'أعد الحساب' })).toBeNull();
    // Still hidden, and still offered: others pay an installment.
    expect((await customise(user)).getByRole('checkbox', { name: 'قسط سلفة' })).not.toBeChecked();
  });
});

describe('the report, the comparison and the files after a loan change', () => {
  it('each says that its figures are from before it, until the run is calculated again', async () => {
    const api = await setup();
    saveView('member-1', { ...DEFAULT_VIEW, design: 'old' });
    const { user } = api.show();
    await openLoans(api, user);
    await skipAndSave(api, user);
    await screen.findByRole('button', { name: 'أعد الحساب' });

    const differences = async () => {
      await user.click(screen.getByRole('button', { name: 'خيارات أخرى للجدول' }));
      await user.click(await screen.findByRole('menuitem', { name: 'عرض فروقات الرواتب' }));
      return within(await screen.findByRole('dialog'));
    };
    expect((await differences()).getByText(OLD_FIGURES)).toBeInTheDocument();
    await closePanel(user);
    await exportTable(user, /^ملف إكسل للمسير كله/);
    expect(await screen.findByText(/^تغيّر شيء بعد آخر حساب، والمبالغ في الملف/)).toBeInTheDocument();
    expect(files).toHaveLength(1);
    await user.click(screen.getByRole('switch'));
    const report = await openSummary(user);
    const loanLine = () => within(document.querySelector<HTMLElement>('[data-summary-group="DEDUCTION"]')!).getAllByRole('listitem').find((item) => item.textContent!.startsWith('قسط سلفة'))!;
    const taken = () => api.payroll.payslips.get(api.run.id)!.flatMap((slip) => slip.lines).filter((line) => `DEDUCTION:${line.code}` === LOAN).reduce((sum, line) => sum + line.amount, 0);
    const old = taken();
    expect(report.getByText(OLD_FIGURES)).toBeInTheDocument();
    expect(loanLine()).toHaveTextContent(formatSar(old));
    await closePanel(user);

    await recalculate(user);
    await waitFor(() => expect(screen.queryByRole('button', { name: 'أعد الحساب' })).toBeNull());
    expect(taken()).toBe(old - 50_000);
    const fresh = await openSummary(user);
    await waitFor(() => expect(loanLine()).toHaveTextContent(formatSar(old - 50_000)));
    expect(fresh.queryByText(OLD_FIGURES)).toBeNull();
    await closePanel(user);
    await user.click(screen.getByRole('switch'));
    expect((await differences()).queryByText(OLD_FIGURES)).toBeNull();
  });
});

describe('a sent run', () => {
  it('its loans are read, its tools work, and nothing can be entered', async () => {
    const api = await setup({ prepare: ({ payroll }) => sendRun(payroll, payroll.runs.find((one) => one.month === NOW)!) });
    const { user } = api.show();
    await api.row();
    await toggleColumns(user, 'قسط سلفة');
    await filterBy(user, 'لديهم إضافات أو خصومات هذا الشهر');
    expect(shownPeople()).toContain(api.person.id);
    const choices = await exportChoices(user);
    expect(choices).not.toContain('رفع إضافات وخصومات');
    expect(choices.some((name) => name.startsWith('ملف إكسل للظاهرين فقط'))).toBe(true);
    const panel = await loansFromRow(api, user);
    expect(panel.queryByRole('button', { name: /^تخطّي|^تعديل السلفة/ })).toBeNull();
    await user.click(card(api).getByRole('button', { name: 'جدول السلفة كاملًا' }));
    expect(read(NOW)[3]).toContain('قيد الانتظار');
    expect(screen.queryByRole('button', { name: `إجراءات قسط ${label(NOW)}` })).toBeNull();
  });
});
