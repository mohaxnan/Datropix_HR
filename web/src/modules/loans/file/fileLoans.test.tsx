import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { NOW, EVERY, at, choose, label, read, rowOf, setup as setupRun } from '@/modules/payroll/run/loans/loanTestKit';
import { renderScreen } from '@/test/fakeApi';
import { EmployeeLoans } from './EmployeeLoans';

vi.setConfig({ testTimeout: 30_000 });
const ALL = [...EVERY, PERMISSION.loansDisburse, PERMISSION.loansRequestOnBehalf];

async function setup({ extra = [], codes = ALL, of = 2 }: { extra?: RequestHandler[]; codes?: readonly string[]; of?: number } = {}) {
  const sent: Array<{ path: string; body: unknown }> = [];
  const note = http.post('*/v1/loans*', () => undefined);
  const watch = http.post('*/v1/loans/:id/:what', async ({ request, params }) => {
    sent.push({ path: String(params.what), body: await request.clone().json() });
    return undefined;
  });
  const api = await setupRun({ extra: () => [watch, note, ...extra] });
  const person = api.people.employees[of]!;
  const view = renderScreen(<EmployeeLoans person={{ ...person, active: true }} />, { client: api.client, permissions: grantedPermissions([...codes]) });
  return { ...api, ...view, person, sent };
}
const list = () => screen.findByRole('table', { name: /^سلف / });
const row = (id: string) => within(document.querySelector<HTMLElement>(`tr[data-loan="${id}"]`)!);
async function open(api: Awaited<ReturnType<typeof setup>>, id = api.long.id) {
  await list();
  await waitFor(() => expect(row(id).getByRole('button')).toBeEnabled());
  await api.user.click(row(id).getByRole('button'));
  return within(await screen.findByRole('dialog', { name: /السلفة$/ }));
}
const tab = (name: string) => screen.getByRole('tab', { name });
const asked = async (name: string) => within(await screen.findByRole('dialog', { name }));
const pdf = () => new File(['%PDF-1.7 synthetic'], 'receipt.pdf', { type: 'application/pdf' });

describe('the list in his file', () => {
  it('has each loan with what is paid and left, its months, the way and the state, and a row for what was paid out', async () => {
    const api = await setup();
    await list();
    const cells = row(api.long.id).getAllByRole('cell').slice(0, 8).map((cell) => cell.textContent);
    expect(cells[0]).toContain('12,000.00');
    expect(cells[1]).toContain('3,000.00');
    expect(cells[2]).toContain('9,000.00');
    expect(cells[3]).toContain('500.00');
    expect(cells[4]).toBe(label(at(-6)));
    expect(cells[5]).toBe(label(at(17)));
    expect(cells[7]).toBe('قيد السداد');
    expect(row(api.long.id).getByText('تجهيز المنزل')).toBeInTheDocument();
    const payouts = within(screen.getByRole('table', { name: /^ما صُرف من سلف/ }));
    expect(payouts.getAllByRole('row')).toHaveLength(api.loans.loans.filter((loan) => loan.employee_id === api.person.id).length + 1);
  });

  it('is not there without the right to read loans, and only read without the right to manage them', async () => {
    const none = await setup({ codes: [PERMISSION.employeeRead] });
    await waitFor(() => expect(none.container.querySelector('section')).toBeNull());
    none.unmount();
    const api = await setup({ codes: [PERMISSION.employeeRead, PERMISSION.loansRead] });
    const drawer = await open(api);
    expect(screen.getByText(/لا تملك صلاحية إدارة السلف/)).toBeInTheDocument();
    expect(drawer.queryByRole('button', { name: 'إضافة كفيل أو وصف' })).toBeNull();
    await api.user.click(tab('جدولة السلفة'));
    expect(within(rowOf(at(1))).queryByRole('button')).toBeNull();
    await api.user.click(tab('السداد المبكر'));
    expect(await drawer.findByText('لا سداد مبكر')).toBeInTheDocument();
    expect(drawer.queryByRole('button', { name: 'إضافة سداد مبكر' })).toBeNull();
  });

  it('nobody changes his own loan', async () => {
    const api = await setup({ of: 0 });
    await list();
    expect(await screen.findByText(/سلفتك|سلفك/)).toBeInTheDocument();
    const mine = api.loans.loans.find((loan) => loan.employee_id === api.person.id)!;
    const drawer = await open(api, mine.id);
    expect(drawer.queryByRole('button', { name: 'إضافة كفيل أو وصف' })).toBeNull();
    await api.user.click(tab('السداد المبكر'));
    expect(drawer.queryByRole('button', { name: 'إضافة سداد مبكر' })).toBeNull();
  });

  it('says when nobody has a loan, and when the list cannot be read', async () => {
    const empty = await setup({ of: 6 });
    expect(await screen.findByText('لا سلف لهذا الموظف')).toBeInTheDocument();
    empty.unmount();
    await setup({ extra: [http.get('*/v1/loans', () => HttpResponse.error())] });
    expect(await screen.findByRole('alert')).toBeInTheDocument();
  });

  it('a new request carries the guarantors as written', async () => {
    const bodies: unknown[] = [];
    const api = await setup({ extra: [http.post('*/v1/loans', async ({ request }) => void bodies.push(await request.clone().json()))] });
    await list();
    await api.user.click(await screen.findByRole('button', { name: 'إضافة سلفة' }));
    const form = within(await screen.findByRole('dialog'));
    await waitFor(() => expect(form.getByRole('combobox', { name: /نوع/ })).toBeEnabled());
    await api.user.type(form.getByRole('textbox', { name: /المبلغ/ }), '1200');
    await api.user.type(form.getByRole('textbox', { name: /عدد الأقساط/ }), '12');
    await api.user.type(form.getByRole('textbox', { name: /أسماء الكفلاء/ }), 'كفيل أول، كفيل ثانٍ');
    await api.user.click(form.getByRole('button', { name: 'أرسل الطلب' }));
    expect(await screen.findByText('أُرسل طلب السلفة للاعتماد.')).toBeInTheDocument();
    expect(bodies).toEqual([expect.objectContaining({ employee_id: api.person.id, guarantor_names: 'كفيل أول، كفيل ثانٍ' })]);
    expect(api.loans.loans.at(-1)!.guarantor_names).toBe('كفيل أول، كفيل ثانٍ');
  });
});

describe('the drawer without a run', () => {
  it('changes the schedule; what an open run holds says so, and that the run is calculated again', async () => {
    const api = await setup();
    await open(api);
    await api.user.click(tab('جدولة السلفة'));
    await waitFor(() => expect(read(NOW)[3]).toBe('قيد الانتظارفي مسير لم يُرسل بعد'));
    await choose(api.user, NOW, 'تخطّي');
    // Nothing else is saved on another schedule meanwhile.
    await api.user.click(tab('السداد المبكر'));
    expect(screen.getByRole('button', { name: 'إضافة سداد مبكر' })).toBeDisabled();
    await api.user.click(screen.getByRole('button', { name: 'حفظ التغيير' }));
    expect(await screen.findByText(/كان أحد الأقساط في مسير لم يُرسل بعد/)).toBeInTheDocument();
    await api.user.click(tab('جدولة السلفة'));
    expect(read(NOW)).toEqual(['0.00', expect.any(String), NOW.slice(0, 4), 'تم تخطيها']);
  });

  it('what a sent run holds has no actions, and the later months have (K6)', async () => {
    const api = await setup();
    api.run.status = 'REVIEWED';
    await open(api);
    await api.user.click(tab('جدولة السلفة'));
    await waitFor(() => expect(read(NOW)[3]).toBe('قيد الانتظارفي مسير أُرسل'));
    expect(within(rowOf(NOW)).queryByRole('button')).toBeNull();
    await choose(api.user, at(1), 'تخطّي');
    await api.user.click(screen.getByRole('button', { name: 'حفظ التغيير' }));
    expect(await screen.findByText('حُفظ جدول السلفة.')).toBeInTheDocument();
  });

  it('adds a guarantor beside those of the request, with who and when, and says that it stands already', async () => {
    const api = await setup();
    api.long.guarantor_names = 'كفيل الطلب';
    const drawer = await open(api);
    const names = () => within(drawer.getByRole('group', { name: 'أسماء الكفلاء' }));
    expect(names().getByText('كفيل الطلب')).toBeInTheDocument();
    const add = async (text: string) => {
      await api.user.click(drawer.getByRole('button', { name: 'إضافة كفيل أو وصف' }));
      const form = await asked('إضافة إلى السلفة');
      if (text) await api.user.type(form.getByRole('textbox', { name: /كفلاء آخرون/ }), text);
      await api.user.click(form.getByRole('button', { name: 'إضافة' }));
      return form;
    };
    const empty = await add('');
    expect(empty.getByText('اكتب اسم كفيل أو وصفًا.')).toBeInTheDocument();
    await api.user.type(empty.getByRole('textbox', { name: /كفلاء آخرون/ }), 'كفيل لاحق');
    await api.user.click(empty.getByRole('button', { name: 'إضافة' }));
    expect(await screen.findByText('أُضيف إلى السلفة.')).toBeInTheDocument();
    expect(names().getByText('كفيل الطلب')).toBeInTheDocument();
    expect(names().getByText('كفيل لاحق').parentElement).toHaveTextContent(`أضافه ${api.people.employees[0]!.full_name_ar}`);
    const again = await add('كفيل لاحق');
    expect(await again.findByText('هذا النص مضاف إلى السلفة من قبل.')).toBeInTheDocument();
  });
});

describe('early payments', () => {
  async function pay(api: Awaited<ReturnType<typeof setup>>, file: File | null = pdf()) {
    const drawer = await open(api);
    await api.user.click(tab('السداد المبكر'));
    await api.user.click(await drawer.findByRole('button', { name: 'إضافة سداد مبكر' }));
    const form = within(await screen.findByRole('dialog', { name: 'سداد مبكر للسلفة' }));
    await waitFor(() => expect(form.getByLabelText(/الملاحظات|ملاحظة/)).toBeEnabled());
    await api.user.click(form.getByRole('radio', { name: /جزء|بعض/ }));
    await api.user.type(form.getByRole('textbox', { name: /المبلغ/ }), '1000');
    await api.user.type(form.getByLabelText(/^تاريخ/), '2026-12-20');
    await api.user.selectOptions(form.getByRole('combobox'), 'CASH');
    await api.user.type(form.getByLabelText(/الملاحظات|ملاحظة/), 'دفعها نقدًا');
    if (file) await api.user.upload(form.getByLabelText(/ملف السداد/), file);
    return { drawer, form, save: () => api.user.click(form.getByRole('button', { name: 'سجّل السداد' })) };
  }

  it('is recorded with its notes and file, and the file opens from its name (K8)', async () => {
    const api = await setup();
    const { drawer, save } = await pay(api);
    await save();
    const payment = within((await drawer.findByRole('heading', { level: 4 })).closest('section')!);
    expect(payment.getByText('دفعها نقدًا')).toBeInTheDocument();
    expect(payment.getByText(new RegExp(`سجّله ${api.people.employees[0]!.full_name_ar}`))).toBeInTheDocument();
    expect(await payment.findByText('receipt.pdf')).toBeInTheDocument();
    expect(api.sent.filter(({ path }) => path === 'settle')).toHaveLength(1);
    await api.user.click(tab('جدولة السلفة'));
    expect(await screen.findByText(/سُجّل سداد مبكر/)).toBeInTheDocument();
  });

  it('a file of another kind is refused before the payment is recorded', async () => {
    const api = await setup();
    const { form, save } = await pay(api, new File(['hello'], 'receipt.pdf', { type: 'application/pdf' }));
    await save();
    expect(await form.findByText(/الملف تالف/)).toBeInTheDocument();
    expect(api.sent).toEqual([]);
  });

  it('when only the file fails, it says that the payment is recorded', async () => {
    const api = await setup({ extra: [http.post('*/v1/files', () => HttpResponse.json({ error: { code: 'SERVICE_UNAVAILABLE', message: 'x', request_id: 'r', details: [] } }, { status: 503 }))] });
    const { drawer, save } = await pay(api);
    await save();
    expect(await screen.findByText(/سُجّل السداد، لكن لم يُرفع الملف/)).toBeInTheDocument();
    expect(await drawer.findByRole('button', { name: /^إضافة ملف/ })).toBeInTheDocument();
    expect(api.sent.filter(({ path }) => path === 'settle')).toHaveLength(1);
  });
});

describe('a loan that is paid by hand', () => {
  it('takes a due date, which stands in the list, and its history says what it was', async () => {
    const api = await setup({ of: 3 });
    const waits = api.loans.loans.find((loan) => loan.employee_id === api.person.id)!;
    const drawer = await open(api, waits.id);
    const due = async (day: string) => {
      await api.user.click(await drawer.findByRole('button', { name: 'تغيير طريقة الصرف' }));
      const form = within(await screen.findByRole('dialog', { name: /طريقة صرف/ }));
      await api.user.clear(form.getByLabelText(/^تاريخ الاستحقاق/));
      if (day) await api.user.type(form.getByLabelText(/^تاريخ الاستحقاق/), day);
      await api.user.click(form.getByRole('button', { name: 'حفظ' }));
    };
    await due('2027-12-20');
    expect(await screen.findByText('حُفظ تاريخ استحقاق الصرف.')).toBeInTheDocument();
    expect(waits.payout_due_on).toBe('2027-12-20');
    await due('');
    expect(await screen.findByText('أُزيل تاريخ استحقاق الصرف.')).toBeInTheDocument();
    await api.user.click(tab('جدولة السلفة'));
    expect(await screen.findByText(/^حُدّد تاريخ استحقاق الصرف/)).toBeInTheDocument();
    expect(screen.getByText(/^أُزيل تاريخ استحقاق الصرف، وكان/)).toBeInTheDocument();
  });
});
