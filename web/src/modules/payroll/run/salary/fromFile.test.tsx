import { screen, waitFor, within } from '@testing-library/react';
import { afterAll, beforeEach, describe, expect, it, vi } from 'vitest';
import { http, HttpResponse } from 'msw';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { calculate, createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { salariesOf } from '@/mocks/salaryChangeMock';
import { renderScreen } from '@/test/fakeApi';
import { PayTab } from '../../PayTab';
import { salaryApi } from './salaryApi';
import { newParts, toInput } from './salaryModel';

// "Edit salary" opened from his file (T-0280 S7): the same drawer, without a run.
vi.setConfig({ testTimeout: 60_000 });
vi.useFakeTimers({ toFake: ['Date'], now: new Date('2026-12-15T09:00:00Z') });
afterAll(() => void vi.useRealTimers());
beforeEach(() => window.history.replaceState(null, '', '/'));
const WAIT = { timeout: 10_000 };

const READ = [PERMISSION.employeeRead, PERMISSION.payrollRunRead];
const HR = grantedPermissions([...READ, PERMISSION.employeeWrite]);

function setup({ runs = true, lose = false } = {}) {
  const people = createPeopleDb({ count: 8 });
  const db = createPayrollDb({ people });
  const him = people.employees[0]!;
  const run = db.runs.find(({ month }) => month === '2026-12')!;
  if (runs) {
    calculate(db, run);
    run.status = 'CALCULATED';
  }
  else db.runs = db.runs.filter(({ status }) => status === 'LOCKED');
  const handlers = [...createPeopleHandlers(people), ...createPayrollHandlers(db)];
  const client = createMockApiClient([...(lose ? [http.post('*/v1/payroll/employees/:id/salary-changes', () => HttpResponse.error())] : []), ...handlers]);
  return { client, store: salariesOf(people), employee: { id: him.id, legal_entity_id: him.legal_entity_id, name: him.full_name_ar, code: him.employee_code } };
}

async function open(api: ReturnType<typeof setup>) {
  const { user } = renderScreen(<PayTab employee={api.employee} />, { client: api.client, permissions: HR });
  await user.click(await screen.findByRole('button', { name: 'تعديل الراتب' }, WAIT));
  const form = within(await screen.findByRole('dialog', { name: 'تعديل الراتب' }, WAIT));
  const box = await form.findByLabelText(/^الراتب الأساسي/, undefined, WAIT);
  await user.clear(box);
  await user.type(box, '9000');
  return { user, form };
}
const basic = () => within(screen.getAllByRole('region', { name: 'مكونات العقد' })[0]!).getByRole('row', { name: /^الراتب الأساسي/ });

describe('a salary edited from the employee file', () => {
  it('starts with this month, and says that the open runs show the amounts once they are calculated again', async () => {
    const { form } = await open(setup());
    expect(form.getByLabelText(/^يبدأ من/)).toHaveValue('2026-12-01');
    expect(form.getByText('إن كان راتبه محسوبًا في مسير مفتوح من هذا التاريخ أو بعده، فاحسب ذلك المسير من جديد بعد الحفظ، وتظهر مبالغه عندها.')).toBeInTheDocument();
    expect(screen.getByRole('dialog').textContent).not.toMatch(/أول شهر|هذا المسير|يدخل في/);
  });

  it('saved: the runs to calculate again are named, then the file shows the new amount', async () => {
    const api = setup();
    const { user, form } = await open(api);
    await user.type(form.getByLabelText(/^سبب التعديل/), 'زيادة سنوية');
    await user.click(form.getByRole('button', { name: 'احفظ التعديل' }));
    expect(await screen.findByText(/^مسيرات يلزم حسابها من جديد: ديسمبر 2026/, undefined, WAIT)).toBeInTheDocument();
    await user.click(within(screen.getByRole('dialog')).getByRole('button', { name: 'إغلاق' }));
    expect(await screen.findByText(/^حُفظ الراتب الجديد، من .+\.$/, undefined, WAIT)).toBeInTheDocument();
    await waitFor(() => expect(basic()).toHaveTextContent('9,000.00'), WAIT);
    expect(api.store.sent).toHaveLength(1);
  });

  it('without an open run it is saved all the same, and the focus goes back to the button', async () => {
    const api = setup({ runs: false });
    const { user, form } = await open(api);
    await user.type(form.getByLabelText(/^سبب التعديل/), 'زيادة سنوية');
    await user.click(form.getByRole('button', { name: 'احفظ التعديل' }));
    expect(await screen.findByText(/^حُفظ الراتب الجديد، من .+\.$/, undefined, WAIT)).toBeInTheDocument();
    await waitFor(() => expect(basic()).toHaveTextContent('9,000.00'), WAIT);
    await waitFor(() => expect(screen.getByRole('button', { name: 'تعديل الراتب' })).toHaveFocus());
  });

  it('his pay was changed elsewhere meanwhile: closed without saving, the file shows the amounts of now', async () => {
    const api = setup();
    const { user, form } = await open(api);
    const before = (await salaryApi.on(api.client, api.employee.id, '2026-12-01')).data!;
    await salaryApi.change(api.client, api.employee.id, toInput(before, newParts(before, { basic_salary: '7777' }), 'تعديل من مكان آخر', false));
    await user.type(form.getByLabelText(/^سبب التعديل/), 'زيادة سنوية');
    await user.click(form.getByRole('button', { name: 'احفظ التعديل' }));
    await form.findAllByText(/7,777\.00/, undefined, WAIT);
    await user.click(form.getAllByRole('button', { name: /إلغاء|إغلاق/ })[0]!);
    await user.click(await screen.findByRole('button', { name: 'إغلاق دون حفظ' }));
    await waitFor(() => expect(basic()).toHaveTextContent('7,777.00'), WAIT);
  });

  it('no answer came: nothing is said to be saved', async () => {
    const { user, form } = await open(setup({ lose: true }));
    await user.type(form.getByLabelText(/^سبب التعديل/), 'زيادة سنوية');
    await user.click(form.getByRole('button', { name: 'احفظ التعديل' }));
    expect(await form.findByRole('button', { name: 'تحقق مرة أخرى' }, WAIT)).toBeInTheDocument();
    expect(screen.queryByText(/^حُفظ الراتب الجديد/)).toBeNull();
  });

  it.each([
    ['who may not write employees', READ],
    ['who may not see payroll runs', [PERMISSION.employeeRead, PERMISSION.employeeWrite]],
  ])('no button for a reader %s', async (_, rights) => {
    const api = setup();
    renderScreen(<PayTab employee={api.employee} />, { client: api.client, permissions: grantedPermissions(rights) });
    expect(await screen.findByText('تُعدَّل هذه المبالغ من تبويب «العقد».', undefined, WAIT)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'تعديل الراتب' })).toBeNull();
  });
});
