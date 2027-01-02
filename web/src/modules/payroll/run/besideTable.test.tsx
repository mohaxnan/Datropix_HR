import { todayCivilDate } from '@datropix/date-utils';
import { act, screen, waitFor, within } from '@testing-library/react';
import { HttpResponse, http } from 'msw';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { addPayGroup, groupOfEmployee, runGroupFields } from '@/mocks/payGroupsMock';
import { calculate, createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { leaveOut } from '@/mocks/salaryHoldsMock';
import { monthOf, shiftMonth } from '@/modules/leave/leaveModel';
import { renderScreen } from '@/test/fakeApi';
import { PayrollRunPage } from '../PayrollRunPage';
import { formatSar } from '../payrollModel';
import { openLeftOut } from './runPageTestKit';

// The payslip beside the table, who is new, a run that changed meanwhile, the move of a left-out person and cells of 0.00
// that open (T-0280 S5, part 3).
vi.setConfig({ testTimeout: 40_000 });

const HR = grantedPermissions([PERMISSION.employeeRead, PERMISSION.payrollRunRead, PERMISSION.payrollRunManage, PERMISSION.payrollRunEditAmounts]);
const READER = grantedPermissions([PERMISSION.employeeRead, PERMISSION.payrollRunRead]);

function setup() {
  const people = createPeopleDb({ count: 5 });
  const db = createPayrollDb({ people });
  const run = db.runs.find((one) => one.month === monthOf(todayCivilDate()))!;
  calculate(db, run);
  const pdf = vi.fn();
  const client = createMockApiClient([
    http.get('*/v1/payroll/runs/:run/payslips/:employee/pdf', ({ params }) => {
      pdf(params.employee);
      return HttpResponse.json({ error: { code: 'INTERNAL', message: 'x', request_id: null, details: [] } }, { status: 500 });
    }),
    ...createPeopleHandlers(people),
    ...createPayrollHandlers(db),
  ]);
  const slips = () => db.payslips.get(run.id)!;
  const person = (id: string) => people.employees.find((one) => one.id === id)!;
  return { db, run, slips, person, pdf, show: (permissions = HR) => renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions, locale: 'ar' }) };
}
const table = () => screen.findByRole('table', { name: /رواتب الموظفين في هذا المسير/ });
const rowOf = (id: string) => document.querySelector<HTMLElement>(`tr[data-employee="${id}"]`)!;
const cellOf = (id: string, column: string) => {
  const heads = [...document.querySelectorAll('[data-column]')].map((head) => head.getAttribute('data-column'));
  return rowOf(id).children[heads.indexOf(column) + 1] as HTMLElement;
};

beforeEach(() => {
  window.history.replaceState(null, '', '/payroll/runs/x');
  vi.spyOn(window, 'matchMedia').mockImplementation(
    (query) => ({ matches: true, media: query, addEventListener: () => {}, removeEventListener: () => {} }) as unknown as MediaQueryList,
  );
});
afterEach(() => vi.restoreAllMocks());

describe('the payslip beside the table', () => {
  it('has both sides with the sums of the server, the net and the payment, goes to the next person and is a preview until approval', async () => {
    const api = setup();
    const [first, second] = api.slips();
    const { user } = api.show();
    await table();
    await user.click(within(cellOf(first!.employee_id, 'payslip')).getByRole('button', { name: 'عرض' }));
    const drawer = within(await screen.findByRole('dialog', { name: 'قسيمة الراتب' }));
    expect(drawer.getByText('عرض تمهيدي')).toBeVisible();
    expect(drawer.getByText(/قد تختلف عن القسيمة النهائية/)).toBeVisible();
    expect(within(drawer.getByRole('region', { name: 'الاستحقاقات' })).getByText('المجموع').parentElement).toHaveTextContent(formatSar(first!.gross_amount));
    expect(within(drawer.getByRole('region', { name: 'الخصومات' })).getByText('المجموع').parentElement).toHaveTextContent(formatSar(first!.deduction_amount));
    expect(drawer.getByText('صافي الراتب').parentElement).toHaveTextContent(formatSar(first!.net_amount));
    expect(drawer.getByText('طريقة الدفع')).toBeVisible();

    await user.click(drawer.getByRole('button', { name: 'تنزيل PDF' }));
    // A download that failed is said here, and not under the name of the next person.
    expect(await drawer.findByRole('alert')).toBeVisible();
    expect(api.pdf).toHaveBeenCalledWith(first!.employee_id);
    await user.click(drawer.getByRole('button', { name: 'الموظف التالي' }));
    expect(drawer.getByText(api.person(second!.employee_id).full_name_ar)).toBeVisible();
    expect(drawer.queryByRole('alert')).toBeNull();
    expect(drawer.getByRole('link', { name: 'القسيمة كاملة بتفاصيل الحساب' })).toHaveAttribute('href', expect.stringContaining(second!.employee_id));
  });

  it('of an approved run is no preview', async () => {
    const api = setup();
    api.run.status = 'APPROVED';
    const { user } = api.show();
    await table();
    await user.click(within(cellOf(api.slips()[0]!.employee_id, 'payslip')).getByRole('button'));
    const drawer = within(await screen.findByRole('dialog', { name: 'قسيمة الراتب' }));
    expect(drawer.queryByText('عرض تمهيدي')).toBeNull();
    expect(drawer.queryByText(/قد تختلف/)).toBeNull();
  });
});

it('only who joined in the month of the run is marked as new', async () => {
  const api = setup();
  const [first, second] = api.slips();
  api.person(first!.employee_id).hire_date = `${api.run.month}-01`;
  api.person(second!.employee_id).hire_date = `${shiftMonth(api.run.month, -1)}-28`;
  api.show();
  await table();
  const nameCell = (id: string) => within(within(rowOf(id)).getByRole('rowheader'));
  await waitFor(() => expect(nameCell(first!.employee_id).getByText('جديد هذا الشهر')).toBeVisible());
  expect(nameCell(second!.employee_id).queryByText('جديد هذا الشهر')).toBeNull();
});

describe('a run that changed meanwhile', () => {
  const comeBack = () => act(() => void document.dispatchEvent(new Event('visibilitychange')));
  const NEWS = /^تغيّر هذا المسير/;

  it('is said on return; refreshing shows it, and nothing is said when nothing changed', async () => {
    const api = setup();
    const { user } = api.show();
    await table();
    comeBack();
    await new Promise((done) => setTimeout(done, 300));
    expect(screen.queryByText(NEWS)).toBeNull();

    api.run.status = 'REVIEWED';
    comeBack();
    expect(await screen.findByText(NEWS)).toBeVisible();
    // The page itself stays as it was until he asks.
    expect(screen.getByRole('button', { name: 'إرسال المسير للموافقة' })).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'تحديث الصفحة' }));
    await waitFor(() => expect(screen.queryByText(NEWS)).toBeNull());
    await waitFor(() => expect(screen.queryByRole('button', { name: 'إرسال المسير للموافقة' })).toBeNull());
  });

  it('once closed is not said again, but the next change is', async () => {
    const api = setup();
    const { user } = api.show();
    await table();
    api.run.needs_recalculation = true;
    comeBack();
    await screen.findByText(NEWS);
    await user.click(screen.getByRole('button', { name: 'ليس الآن' }));
    comeBack();
    await new Promise((done) => setTimeout(done, 300));
    expect(screen.queryByText(NEWS)).toBeNull();
    api.run.status = 'REVIEWED';
    comeBack();
    expect(await screen.findByText(NEWS)).toBeVisible();
  });
});

describe('the move of a left-out person', () => {
  function withGroup() {
    const api = setup();
    const target = addPayGroup(api.db, { legal_entity_id: api.run.legal_entity_id, name_ar: 'مجموعة المشاريع', name_en: 'Projects' });
    Object.assign(api.run, runGroupFields(api.db, api.run.legal_entity_id));
    const him = api.slips()[2]!.employee_id;
    leaveOut(api.db, api.run.id, him, 'NO_CONTRACT');
    return { ...api, target, him };
  }

  it('puts him into another group from the month after the run on', async () => {
    const api = withGroup();
    const { user } = api.show();
    await table();
    await openLeftOut(user);
    await user.click(await screen.findByRole('button', { name: /^نقل إلى مجموعة أخرى/ }));
    await user.selectOptions(await screen.findByRole('combobox', { name: /المجموعة/ }), api.target.id);
    const dialog = within(screen.getAllByRole('dialog').at(-1)!);
    const next = shiftMonth(api.run.month, 1);
    await waitFor(() => expect(dialog.getByDisplayValue(next)).toBeInTheDocument());
    await waitFor(async () => {
      const send = dialog.queryByRole('button', { name: /^نقل/ });
      if (send) await user.click(send);
      expect(groupOfEmployee(api.db, api.him, api.run.legal_entity_id, next)).toBe(api.target.id);
    });
    // The button that was pressed has the focus again.
    await waitFor(() => expect(screen.getByRole('button', { name: /^نقل إلى مجموعة أخرى/ })).toHaveFocus());
    // The run itself keeps its people.
    expect(groupOfEmployee(api.db, api.him, api.run.legal_entity_id, api.run.month)).toBe(api.run.pay_group_id);
  });

  it('is not offered to a reader, nor without another group', async () => {
    const api = withGroup();
    const reader = api.show(READER);
    await table();
    await openLeftOut(reader.user);
    await screen.findByRole('row', { name: /لا يوجد عقد للشهر/ });
    expect(screen.queryByRole('button', { name: /^نقل إلى مجموعة أخرى/ })).toBeNull();
    reader.unmount();
    api.target.active = false;
    const { user } = api.show();
    await table();
    await openLeftOut(user);
    await screen.findByRole('row', { name: /لا يوجد عقد للشهر/ });
    expect(screen.queryByRole('button', { name: /^نقل إلى مجموعة أخرى/ })).toBeNull();
  });
});

it('a cell of 0.00 opens and says that there is nothing; the arrow keys lead to it, the Tab key does not', async () => {
  const api = setup();
  const [first, second] = api.slips();
  first!.lines = first!.lines.filter((line) => line.code !== 'HOUSING');
  const { user } = api.show();
  await table();
  const zero = within(cellOf(first!.employee_id, 'EARNING:HOUSING')).getByRole('button');
  expect(zero).toHaveAttribute('tabindex', '-1');
  expect(within(cellOf(second!.employee_id, 'EARNING:HOUSING')).getByRole('button')).not.toHaveAttribute('tabindex');
  const all = [...rowOf(first!.employee_id).querySelectorAll<HTMLElement>('[data-amount], [data-cell-button]')];
  const before = all[all.indexOf(zero) - 1]!;
  before.focus();
  rowOf(first!.employee_id).style.direction = 'rtl';
  await user.keyboard('{ArrowLeft}');
  expect(zero).toHaveFocus();
  await user.keyboard('{ArrowRight}');
  expect(before).toHaveFocus();
  await user.click(zero);
  const drawer = within(await screen.findByRole('dialog', { name: 'بدل سكن' }));
  expect(drawer.getByText('لا شيء من هذا البند في راتبه لهذا الشهر.')).toBeVisible();
  expect(drawer.queryByText('أُدخل يدويًا في المسير')).toBeNull();
  await user.click(drawer.getByRole('button', { name: 'الموظف التالي' }));
  expect(drawer.queryByText('لا شيء من هذا البند في راتبه لهذا الشهر.')).toBeNull();
});
