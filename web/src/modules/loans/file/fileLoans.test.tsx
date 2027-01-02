import { fireEvent, screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { NOW, EVERY, at, choose, label, read, rowOf, setup as setupRun } from '@/modules/payroll/run/loans/loanTestKit';
import { renderScreen } from '@/test/fakeApi';
import { posts } from '@/test/lostAnswers';
import { decideChange } from '@/mocks/loansRules';
import { loansApi } from '../loansApi';
import { EmployeeLoans } from './EmployeeLoans';

vi.setConfig({ testTimeout: 30_000 });
const ALL = [...EVERY, PERMISSION.loansDisburse, PERMISSION.loansRequestOnBehalf];

async function setup({ extra = [], codes = ALL, of = 2, lost }: { lost?: (request: Request) => boolean; extra?: RequestHandler[]; codes?: readonly string[]; of?: number } = {}) {
  const sent: Array<{ path: string; body: unknown }> = [];
  const note = http.post('*/v1/loans*', () => undefined);
  const watch = http.post('*/v1/loans/:id/:what', async ({ request, params }) => {
    sent.push({ path: String(params.what), body: await request.clone().json() });
    return undefined;
  });
  const api = await setupRun({ extra: () => [watch, note, ...extra], lost });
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
/** The form of a new loan for him, with an amount and its months. */
async function request(api: Awaited<ReturnType<typeof setup>>) {
  await list();
  await api.user.click(await screen.findByRole('button', { name: 'إضافة سلفة' }));
  const form = within(await screen.findByRole('dialog'));
  await waitFor(() => expect(form.getByRole('combobox', { name: /نوع/ })).toBeEnabled());
  await api.user.type(form.getByRole('textbox', { name: /المبلغ/ }), '1200');
  await api.user.type(form.getByRole('textbox', { name: /عدد الأقساط/ }), '12');
  return { form, send: () => api.user.click(form.getByRole('button', { name: 'أرسل الطلب' })) };
}
const pdf = () => new File(['%PDF-1.7 synthetic'], 'receipt.pdf', { type: 'application/pdf' });

/** Opens the dialog of an early payment and writes one of 1,000.00. */
async function again(api: Awaited<ReturnType<typeof setup>>, file: File | null = pdf()) {
  const drawer = within(screen.getByRole('dialog', { name: /السلفة$/ }));
  await waitFor(() => expect(drawer.getByRole('button', { name: 'إضافة سداد مبكر' })).toBeEnabled());
  await api.user.click(drawer.getByRole('button', { name: 'إضافة سداد مبكر' }));
  const form = within(await screen.findByRole('dialog', { name: 'سداد مبكر للسلفة' }));
  await waitFor(() => expect(form.getByLabelText(/الملاحظات|ملاحظة/)).toBeEnabled());
  await api.user.click(form.getByRole('radio', { name: /جزء|بعض/ }));
  await api.user.clear(form.getByRole('textbox', { name: /المبلغ/ }));
  await api.user.type(form.getByRole('textbox', { name: /المبلغ/ }), '1000');
  await api.user.type(form.getByLabelText(/^تاريخ/), '2026-12-20');
  await api.user.selectOptions(form.getByRole('combobox'), 'CASH');
  await api.user.type(form.getByLabelText(/الملاحظات|ملاحظة/), 'دفعها نقدًا');
  if (file) await api.user.upload(form.getByLabelText(/ملف السداد/), file);
  return { drawer, form, save: () => api.user.click(form.getByRole('button', { name: 'سجّل السداد' })) };
}
async function pay(api: Awaited<ReturnType<typeof setup>>, file: File | null = pdf()) {
  await open(api);
  await api.user.click(tab('السداد المبكر'));
  return again(api, file);
}
/** His own request to pay 1,000.00 early, already approved. */
async function approvedPayment(api: Awaited<ReturnType<typeof setup>>) {
  // The screen has read who is signed in.
  await list();
  await waitFor(() => expect(row(api.long.id).getByRole('button')).toBeEnabled());
  const signedIn = api.loans.meEmployeeId;
  api.loans.meEmployeeId = api.person.id;
  await loansApi.requestChange(api.client, api.long.id, { kind: 'SETTLE', amount: 100_000, effect: 'FEWER_INSTALLMENTS' });
  api.loans.meEmployeeId = signedIn;
  const change = api.loans.changes[0]!;
  decideChange(api.loans, change.id, true);
  return change;
}

describe('the list in his file', () => {
  it('has each loan with what is paid and left, its months, the way and the state, and a row for what was paid out', async () => {
    const api = await setup();
    await list();
    const cells = row(api.long.id).getAllByRole('cell').slice(0, 8).map((cell) => cell.textContent);
    expect(cells[0]).toContain('12,000.00');
    expect(cells[1]).toContain('500.00');
    expect(cells[2]).toContain('9,000.00');
    expect(cells[3]).toContain('3,000.00');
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

  it('a new request carries the guarantors as written, its due date and its files, which are no signed paper', async () => {
    const bodies: unknown[] = [];
    const api = await setup({ extra: [http.post('*/v1/loans', async ({ request }) => void bodies.push(await request.clone().json()))] });
    const { form, send } = await request(api);
    await api.user.type(form.getByRole('textbox', { name: /أسماء الكفلاء/ }), 'كفيل أول، كفيل ثانٍ');
    expect(form.getAllByText(/يقرؤها|يراها|تظهر/).length).toBeGreaterThan(0);
    expect(await form.findByText('يدويًا خارج النظام', { exact: false })).toBeInTheDocument();
    await send();
    // By hand it needs its day, and says so before anything is sent.
    expect(form.getByLabelText(/^تاريخ استحقاق الصرف/)).toHaveAccessibleDescription(/هذا الحقل مطلوب|مطلوب/);
    expect(bodies).toEqual([]);
    await api.user.type(form.getByLabelText(/^تاريخ استحقاق الصرف/), '2026-12-20');
    fireEvent.change(form.getByTestId('attachments-file'), { target: { files: [pdf()] } });
    await form.findAllByText('receipt.pdf');
    await waitFor(() => expect(api.files.files.at(-1)!.record.status).not.toBe('AWAITING_UPLOAD'));
    await send();
    expect(await screen.findByText('أُرسل طلب السلفة للاعتماد.')).toBeInTheDocument();
    expect(bodies).toEqual([expect.objectContaining({ employee_id: api.person.id, guarantor_names: 'كفيل أول، كفيل ثانٍ', payout_way: 'OUTSIDE', payout_due_on: '2026-12-20', file_ids: [expect.any(String)] })]);
    const made = api.loans.loans.at(-1)!;
    expect(api.files.files.at(-1)!.record).toMatchObject({ owner_type: 'loan_request_file', owner_id: made.id });
    await waitFor(() => expect(row(made.id).getByText('بانتظار الاعتماد', { exact: false })).toBeInTheDocument());
    const drawer = await open(api, made.id);
    expect(drawer.getByText(/ · لم تُصرف بعد$/)).toBeInTheDocument();
    expect(await drawer.findByRole('button', { name: /ملفات الطلب: / })).toBeInTheDocument();
    expect(drawer.getByRole('button', { name: /الأوراق الموقّعة: / })).toHaveTextContent('إضافة مرفق');
  });

  it('a loan that is paid with the run has no due date', async () => {
    const api = await setup();
    api.loans.types.forEach((type) => Object.assign(type, { payout_ways: ['IN_RUN', 'OUTSIDE'], default_payout: 'IN_RUN' }));
    const { form, send } = await request(api);
    expect(await form.findByRole('radio', { name: /^مع مسير الرواتب/ })).toBeChecked();
    expect(form.queryByLabelText(/^تاريخ استحقاق الصرف/)).toBeNull();
    await api.user.click(form.getByRole('radio', { name: /^يدويًا/ }));
    await api.user.type(form.getByLabelText(/^تاريخ استحقاق الصرف/), '2030-12-20');
    await send();
    expect(form.getByLabelText(/^تاريخ استحقاق الصرف/)).toHaveAccessibleDescription(/سنتين/);
    await api.user.click(form.getByRole('radio', { name: /^مع مسير الرواتب/ }));
    await send();
    expect(await screen.findByText('أُرسل طلب السلفة للاعتماد.')).toBeInTheDocument();
    expect(api.loans.loans.at(-1)).toMatchObject({ payout_way: 'IN_RUN', payout_due_on: null });
  });

  it('a request whose answer is lost is looked up, and is there once (q1029-1)', async () => {
    const api = await setup({ lost: posts('/v1/loans') });
    const before = api.loans.loans.length;
    const { form, send } = await request(api);
    await api.user.type(await form.findByLabelText(/^تاريخ استحقاق الصرف/), '2026-12-20');
    await send();
    expect(await screen.findByText('أُرسل طلب السلفة للاعتماد.')).toBeInTheDocument();
    expect(api.loans.loans).toHaveLength(before + 1);
  });

  it('a request that never arrived says so and is sent again; while it is not known nothing is sent', async () => {
    let down = true;
    let blind = false;
    let tries = 0;
    const api = await setup({
      extra: [
        http.post('*/v1/loans', () => {
          tries += 1;
          if (!down) return undefined;
          blind = true;
          return HttpResponse.error();
        }),
        http.get('*/v1/loans', () => (blind ? HttpResponse.error() : undefined)),
      ],
    });
    const before = api.loans.loans.length;
    const { form, send } = await request(api);
    await api.user.type(await form.findByLabelText(/^تاريخ استحقاق الصرف/), '2026-12-20');
    await send();
    expect(await form.findByText(/ولا نعرف هل أُرسل الطلب/)).toBeInTheDocument();
    await api.user.click(form.getByRole('button', { name: 'تحقّق هل أُرسل' }));
    expect(tries).toBe(1);
    blind = false;
    await api.user.click(await form.findByRole('button', { name: 'تحقّق هل أُرسل' }));
    expect(await form.findByText(/وتأكدنا أن الطلب لم يُرسل/)).toBeInTheDocument();
    down = false;
    await send();
    expect(await screen.findByText('أُرسل طلب السلفة للاعتماد.')).toBeInTheDocument();
    expect(tries).toBe(2);
    expect(api.loans.loans).toHaveLength(before + 1);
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

describe('an early payment whose answer is lost (q1029-1)', () => {
  const payments = (api: Awaited<ReturnType<typeof setup>>) => api.loans.settlements.get(api.long.id) ?? [];
  const settled = (api: Awaited<ReturnType<typeof setup>>) => api.sent.filter(({ path }) => path === 'settle');

  it('without a request: it is found, its file goes to it, and it is there once', async () => {
    const api = await setup({ lost: posts('/settle') });
    const { drawer, save } = await pay(api);
    await save();
    expect(await drawer.findByText('receipt.pdf')).toBeInTheDocument();
    expect(payments(api)).toHaveLength(1);
    expect(settled(api)).toHaveLength(1);
    expect(api.files.files.at(-1)!.record).toMatchObject({ owner_type: 'loan_settlement', owner_id: payments(api)[0]!.id });
  });

  it('with an approved request: it is found, and the request is closed by it', async () => {
    const api = await setup({ lost: posts('/settle') });
    const change = await approvedPayment(api);
    const { drawer, save } = await pay(api);
    await save();
    expect(await drawer.findByText('receipt.pdf')).toBeInTheDocument();
    expect(payments(api)).toHaveLength(1);
    expect(change.status).toBe('APPLIED');
  });

  it('the same amount was paid before: the earlier payment is not taken for this one', async () => {
    let down = false;
    const api = await setup({ extra: [http.post('*/v1/loans/:id/settle', () => (down ? HttpResponse.error() : undefined))] });
    const first = await pay(api, null);
    await first.save();
    await first.drawer.findByRole('heading', { level: 4 });
    down = true;
    const second = await again(api, null);
    await second.save();
    expect(await second.form.findByText(/وتأكدنا أن شيئًا لم يُسجَّل/)).toBeInTheDocument();
    expect(payments(api)).toHaveLength(1);
    down = false;
    await second.save();
    await waitFor(() => expect(payments(api)).toHaveLength(2));
  });

  it('not readable: the button only looks, until it is known', async () => {
    let blind = false;
    const api = await setup({
      lost: (request) => posts('/settle')(request) && (blind = true),
      extra: [http.get('*/v1/loans/:id/settlements', () => (blind ? HttpResponse.error() : undefined))],
    });
    const { drawer, form, save } = await pay(api);
    await save();
    expect(await form.findByText(/ولا نعرف هل سُجّل/)).toBeInTheDocument();
    expect(form.queryByRole('button', { name: 'سجّل السداد' })).toBeNull();
    await api.user.click(form.getByRole('button', { name: 'تحقّق هل سُجّل' }));
    expect(settled(api)).toHaveLength(1);
    blind = false;
    await api.user.click(await form.findByRole('button', { name: 'تحقّق هل سُجّل' }));
    expect(await drawer.findByText('receipt.pdf')).toBeInTheDocument();
    expect(settled(api)).toHaveLength(1);
    expect(payments(api)).toHaveLength(1);
  });

  it('only the answer of the upload is lost: the files are read, and nothing is said to be missing (q1029-4)', async () => {
    const api = await setup({ lost: (request) => request.method === 'PUT' && request.url.endsWith('/content') });
    const { drawer, save } = await pay(api);
    await save();
    expect(await drawer.findByText('receipt.pdf')).toBeInTheDocument();
    expect(screen.queryByText(/لم يُرفع الملف/)).toBeNull();
  });
});

describe('the requests behind an early payment (q1029-2)', () => {
  it('not readable: a payment is not offered, says why, and a retry brings it back', async () => {
    let broken = true;
    const api = await setup({ extra: [http.get('*/v1/loans/:id/change-requests', () => (broken ? new HttpResponse(null, { status: 500 }) : undefined))] });
    const drawer = await open(api);
    await api.user.click(tab('السداد المبكر'));
    expect(await drawer.findByText(/^تعذّرت قراءة طلبات الموظف، /)).toBeInTheDocument();
    expect(drawer.getByRole('button', { name: 'إضافة سداد مبكر' })).toBeDisabled();
    broken = false;
    await api.user.click(drawer.getByRole('button', { name: 'اقرأ الطلبات مرة أخرى' }));
    await waitFor(() => expect(drawer.getByRole('button', { name: 'إضافة سداد مبكر' })).toBeEnabled());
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
      await api.user.clear(form.getByLabelText(/^تاريخ استحقاق الصرف/));
      if (day) await api.user.type(form.getByLabelText(/^تاريخ استحقاق الصرف/), day);
      await api.user.click(form.getByRole('button', { name: 'حفظ' }));
    };
    await due('2027-12-20');
    expect(await screen.findByText('حُفظ تاريخ استحقاق الصرف.')).toBeInTheDocument();
    expect(waits.payout_due_on).toBe('2027-12-20');
    expect(screen.getByText('لم تُصرف بعد')).toBeInTheDocument();
    await due('');
    expect(await screen.findByText('أُزيل تاريخ استحقاق الصرف.')).toBeInTheDocument();
    await api.user.click(tab('جدولة السلفة'));
    expect(await screen.findByText(/^حُدّد تاريخ استحقاق الصرف/)).toBeInTheDocument();
    expect(screen.getByText(/^أُزيل تاريخ استحقاق الصرف، وكان/)).toBeInTheDocument();
  });
});
