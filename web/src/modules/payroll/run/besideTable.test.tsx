import { todayCivilDate } from '@datropix/date-utils';
import { act, screen, waitFor, within } from '@testing-library/react';
import { type HttpHandler, HttpResponse, http } from 'msw';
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
import { openLeftOut, rowNote } from './runPageTestKit';

// The payslip beside the table, who is new, a run that changed meanwhile, the move of a left-out person and cells of 0.00
// that open (T-0280 S5, part 3).
vi.setConfig({ testTimeout: 40_000 });

const HR = grantedPermissions([PERMISSION.employeeRead, PERMISSION.payrollRunRead, PERMISSION.payrollRunManage, PERMISSION.payrollRunEditAmounts]);
const READER = grantedPermissions([PERMISSION.employeeRead, PERMISSION.payrollRunRead]);

function setup(first: HttpHandler[] = []) {
  const people = createPeopleDb({ count: 5 });
  const db = createPayrollDb({ people });
  const run = db.runs.find((one) => one.month === monthOf(todayCivilDate()))!;
  calculate(db, run);
  const pdf = vi.fn();
  // The last question of the move form: asked once the page has its code and the list of runs.
  let asked = () => {};
  const membersAsked = new Promise<void>((resolve) => { asked = resolve; });
  const client = createMockApiClient([
    http.get('*/v1/payroll/pay-groups/:id/members', () => asked()),
    ...first,
    http.get('*/v1/payroll/runs/:run/payslips/:employee/pdf', ({ params }) => {
      pdf(params.employee);
      return HttpResponse.json({ error: { code: 'INTERNAL', message: 'x', request_id: null, details: [] } }, { status: 500 });
    }),
    ...createPeopleHandlers(people),
    ...createPayrollHandlers(db),
  ]);
  const slips = () => db.payslips.get(run.id)!;
  const person = (id: string) => people.employees.find((one) => one.id === id)!;
  return { db, run, slips, person, pdf, membersAsked, show: (permissions = HR) => renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions, locale: 'ar' }) };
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

it('who was moved into the group is marked, with the old group where its name may be known', async () => {
  const api = setup();
  const [first, second, third] = api.slips();
  for (const slip of [first!, second!, third!]) api.person(slip.employee_id).hire_date = `${shiftMonth(api.run.month, -3)}-01`;
  api.db.movedFrom = new Map([
    [first!.employee_id, { id: '11111111-0000-4000-8000-000000000001', name_ar: 'مجموعة الفروع', name_en: null }],
    [second!.employee_id, { id: null, name_ar: null, name_en: null }],
  ]);
  const { user } = api.show();
  await table();
  const nameCell = (id: string) => within(within(rowOf(id)).getByRole('rowheader'));
  expect(nameCell(first!.employee_id).getByText('موظف منقول')).toBeVisible();
  expect(nameCell(second!.employee_id).getByText('موظف منقول')).toBeVisible();
  expect(nameCell(third!.employee_id).queryByText('موظف منقول')).toBeNull();
  expect(await rowNote(user, rowOf(first!.employee_id))).toHaveTextContent('كان راتبه السابق لهذا المسير في مجموعة «مجموعة الفروع».');
  await user.keyboard('{Escape}');
  expect(await rowNote(user, rowOf(second!.employee_id))).toHaveTextContent('كان راتبه السابق لهذا المسير في مجموعة أخرى.');
});

it('an amount closes in the new view and leads back in the old one', async () => {
  const api = setup();
  const id = api.slips()[0]!.employee_id;
  const { user } = api.show();
  await table();
  const last = async () => {
    await user.click(within(cellOf(id, 'BASIC')).getAllByRole('button')[0]!);
    return within(await screen.findByRole('dialog')).getAllByRole('button').map((button) => button.textContent);
  };
  expect(await last()).toContain('إغلاق');
  await user.keyboard('{Escape}');
  await user.click(screen.getByRole('switch', { name: 'جدول الرواتب الجديد' }));
  expect(await last()).toContain('عودة');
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
  function withGroup(first: HttpHandler[] = []) {
    const api = setup(first);
    const target = addPayGroup(api.db, { legal_entity_id: api.run.legal_entity_id, name_ar: 'مجموعة المشاريع', name_en: 'Projects' });
    Object.assign(api.run, runGroupFields(api.db, api.run.legal_entity_id));
    const him = api.slips()[2]!.employee_id;
    leaveOut(api.db, api.run.id, him, 'NO_CONTRACT');
    return { ...api, target, him };
  }

  const openMove = async (user: ReturnType<ReturnType<typeof setup>['show']>['user'], api: Pick<ReturnType<typeof withGroup>, 'target' | 'membersAsked'>) => {
    await table();
    await openLeftOut(user);
    await user.click(await screen.findByRole('button', { name: /^نقل إلى مجموعة أخرى/ }));
    // Its code and two answers come one after the other: how long that takes is up to the machine.
    await api.membersAsked;
    await user.selectOptions(await screen.findByRole('combobox', { name: /المجموعة/ }), api.target.id);
    const dialog = within(screen.getAllByRole('dialog').at(-1)!);
    return { dialog, send: async () => user.click(await dialog.findByRole('button', { name: /^نقل/ })) };
  };

  it('puts him into another group from the month after the run on', async () => {
    const api = withGroup();
    const { user } = api.show();
    const { dialog } = await openMove(user, api);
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

  it('offers the month after the latest run of his group, not after this one', async () => {
    const api = withGroup();
    const later = shiftMonth(api.run.month, 2);
    api.db.runs.push({ ...api.run, id: '90000000-0000-4000-8000-0000000000aa', month: later, status: 'DRAFT' });
    const { user } = api.show();
    const { dialog } = await openMove(user, api);
    expect(dialog.getByDisplayValue(shiftMonth(later, 1))).toBeInTheDocument();
  });

  it('that the server refuses says why in the form, and nobody is moved', async () => {
    const api = withGroup();
    const next = shiftMonth(api.run.month, 1);
    const { user } = api.show();
    const { dialog, send } = await openMove(user, api);
    // Somebody opened that month of the other group meanwhile.
    api.db.runs.push({ ...api.run, id: '90000000-0000-4000-8000-0000000000ab', month: shiftMonth(next, 1), ...{ pay_group_id: api.target.id } });
    await send();
    expect(await dialog.findByText('لم يُنقل هؤلاء:', { exact: false })).toBeVisible();
    expect(groupOfEmployee(api.db, api.him, api.run.legal_entity_id, next)).toBe(api.run.pay_group_id);
    await user.click(dialog.getAllByRole('button', { name: 'إغلاق' })[0]!);
    expect(document.querySelector('[data-run-toast]')).toBeNull();
  });

  it('whose answer was lost is a warning that stays over the list, not a message of success', async () => {
    const api = withGroup([http.post('*/v1/payroll/pay-groups/:id/members', () => HttpResponse.error())]);
    const { user } = api.show();
    const { dialog, send } = await openMove(user, api);
    await send();
    expect(await dialog.findByRole('alert')).toHaveTextContent(/لم يصل رد الخادم/);
    await user.click(dialog.getAllByRole('button', { name: 'إغلاق' })[0]!);
    const list = within(await screen.findByRole('dialog', { name: 'الموظفون المستبعدون' }));
    const warning = await list.findByText(/لم يصل/);
    expect(document.querySelector('[data-run-toast]')).toBeNull();
    await waitFor(() => expect(warning.closest('[role="status"]')).toHaveFocus());
    // The next try takes it away.
    await user.click(list.getByRole('button', { name: /^نقل إلى مجموعة أخرى/ }));
    await waitFor(() => expect(screen.queryByText(/لم يصل/)).toBeNull());
  });

  it.each([
    ['the runs of the group', '*/v1/payroll/runs', 'pay_group_id'],
    ['its members', '*/v1/payroll/pay-groups/:id/members', 'month'],
    ['the groups', '*/v1/payroll/pay-groups', ''],
  ])('waits for %s, says so, and then has every field', async (_, path, asks) => {
    let release = () => {};
    const gate = new Promise<void>((resolve) => { release = resolve; });
    const api = withGroup([
      http.get(path, async ({ request }) => {
        if (!asks || new URL(request.url).searchParams.has(asks)) await gate;
        return undefined;
      }),
    ]);
    const { user } = api.show();
    await table();
    await openLeftOut(user);
    await screen.findByRole('row', { name: /لا يوجد عقد للشهر/ });
    if (asks) {
      await user.click(await screen.findByRole('button', { name: /^نقل إلى مجموعة أخرى/ }));
      expect(await screen.findByRole('dialog', { name: `نقل ${api.person(api.him).full_name_ar} إلى مجموعة رواتب أخرى` })).toBeVisible();
      await new Promise((done) => setTimeout(done, 1_200));
      expect(screen.queryByRole('combobox', { name: /المجموعة/ })).toBeNull();
      release();
    } else {
      // Without the groups nobody knows where he could go: the button comes with them.
      expect(screen.queryByRole('button', { name: /^نقل إلى مجموعة أخرى/ })).toBeNull();
      release();
      await user.click(await screen.findByRole('button', { name: /^نقل إلى مجموعة أخرى/ }));
    }
    await api.membersAsked;
    const field = await screen.findByRole('combobox', { name: /المجموعة/ });
    expect(within(field).getByRole('option', { name: 'مجموعة المشاريع' })).toBeInTheDocument();
    expect(screen.getByDisplayValue(shiftMonth(api.run.month, 1))).toBeInTheDocument();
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

describe('an item somebody has no line of', () => {
  const LINE = { quantity: null, unit: null, rate_bp: null, name_ar: null, name_en: null };
  const ABOUT_LOAN = 'هذا مبلغ سلفة يُصرف للموظف، لا أجر: لا يدخل في أجر التأمينات ولا في حدود الخصم. يُسترد بالأقساط بعد شهر هذا المسير.';

  it('a 0.00 of a loan paid out says nothing of a loan, also when he is stepped to from somebody who has one', async () => {
    const api = setup();
    const [first, second] = api.slips();
    first!.lines.push({ ...LINE, code: 'LOAN_PAYOUT', kind: 'EARNING', amount: 300_000 });
    const { user } = api.show();
    await table();
    await user.click(within(cellOf(second!.employee_id, 'EARNING:LOAN_PAYOUT')).getByRole('button'));
    const drawer = within(await screen.findByRole('dialog'));
    expect(drawer.getByText('لا شيء من هذا البند في راتبه لهذا الشهر.')).toBeVisible();
    expect(drawer.queryByText(ABOUT_LOAN)).toBeNull();
    await user.click(drawer.getByRole('button', { name: 'الموظف السابق' }));
    expect(drawer.getByText(ABOUT_LOAN)).toBeVisible();
    await user.click(drawer.getByRole('button', { name: 'الموظف التالي' }));
    expect(drawer.queryByText(ABOUT_LOAN)).toBeNull();
  });

  it('a 0.00 of a custody charge has no note on the charge', async () => {
    const api = setup();
    const [first, second] = api.slips();
    first!.lines.push({ ...LINE, code: 'CUSTODY_DAMAGE', kind: 'DEDUCTION', amount: 20_000 });
    const { user } = api.show();
    await table();
    await user.click(within(cellOf(first!.employee_id, 'DEDUCTION:CUSTODY_DAMAGE')).getByRole('button'));
    const drawer = within(await screen.findByRole('dialog'));
    const note = drawer.getByText('مبلغ قُرّر على الموظف عن عهدة تلفت أو فُقدت أو نقصت. لا يُخصم منه في الشهر أكثر من أجر خمسة أيام.');
    expect(note).toBeVisible();
    await user.click(drawer.getByRole('button', { name: 'الموظف التالي' }));
    expect(drawer.getByText(api.person(second!.employee_id).full_name_ar)).toBeVisible();
    expect(drawer.queryByText('مبلغ قُرّر على الموظف عن عهدة تلفت أو فُقدت أو نقصت. لا يُخصم منه في الشهر أكثر من أجر خمسة أيام.')).toBeNull();
  });

  it('a deduction that the legal limit moved on as a whole is said as moved, not as nothing', async () => {
    const api = setup();
    const [first, second] = api.slips();
    first!.lines.push({ ...LINE, code: 'LOAN_INSTALLMENT', kind: 'DEDUCTION', amount: 20_000 });
    second!.facts.carried_forward = [{ code: 'LOAN_INSTALLMENT', amount: 45_000, reason: 'ART_93_HALF_WAGE_CAP' }];
    const { user } = api.show();
    await table();
    await user.click(within(cellOf(second!.employee_id, 'DEDUCTION:LOAN_INSTALLMENT')).getByRole('button'));
    const drawer = within(await screen.findByRole('dialog'));
    expect(within(drawer.getByRole('region', { name: 'مبالغ مُرحَّلة إلى الشهر القادم' })).getAllByText(formatSar(45_000)).length).toBeGreaterThan(0);
    expect(drawer.queryByText('لا شيء من هذا البند في راتبه لهذا الشهر.')).toBeNull();
    expect(drawer.queryByText('أُدخل يدويًا في المسير')).toBeNull();
  });

  it('lines that were not sent are not known: no 0.00 in the drawer, and the payslip says it', async () => {
    const api = setup();
    const [first, second] = api.slips();
    second!.lines = [];
    const { user } = api.show();
    await table();
    await user.click(within(cellOf(first!.employee_id, 'EARNING:HOUSING')).getByRole('button'));
    const drawer = within(await screen.findByRole('dialog', { name: 'بدل سكن' }));
    await user.click(drawer.getByRole('button', { name: 'الموظف التالي' }));
    expect(drawer.getByText(/^لم يُرسل الخادم بنود راتبه/)).toBeVisible();
    expect(drawer.getAllByText('غير معروف').length).toBe(2);
    expect(drawer.queryByText(/0\.00/)).toBeNull();
    expect(drawer.queryByText('لا شيء من هذا البند في راتبه لهذا الشهر.')).toBeNull();
    await user.keyboard('{Escape}');
    await user.click(within(cellOf(second!.employee_id, 'payslip')).getByRole('button'));
    expect(within(await screen.findByRole('dialog', { name: 'قسيمة الراتب' })).getByText(/^لم يُرسل الخادم بنود هذه القسيمة/)).toBeVisible();
  });
});
